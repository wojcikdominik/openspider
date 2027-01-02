use super::{
    capture::Capture, intercept::Intercept, protocol, Device, RenderError, RenderOpts,
    RenderedPage, ScreenshotFormat, WaitResult,
};
use base64::{prelude::BASE64_STANDARD, Engine};
use chromiumoxide::{
    cdp::browser_protocol::{
        browser::{
            PermissionDescriptor, PermissionSetting, SetDownloadBehaviorBehavior,
            SetDownloadBehaviorParams, SetPermissionParams,
        },
        emulation::{SetDeviceMetricsOverrideParams, SetTouchEmulationEnabledParams},
        network::{
            CookieParam, Headers, SetBypassServiceWorkerParams, SetCookiesParams,
            SetExtraHttpHeadersParams,
        },
        page::{
            CaptureScreenshotFormat, CaptureScreenshotParams, EventFrameNavigated,
            EventLoadEventFired, NavigateParams, StopLoadingParams,
        },
        target::{CreateBrowserContextParams, CreateTargetParams},
    },
    Browser, Page,
};
use futures_util::{FutureExt, StreamExt};
use os_model::{ImageRenderFacts, RenderTimings, ScreenshotTile};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

#[cfg(test)]
pub(super) type TargetSender =
    tokio::sync::mpsc::UnboundedSender<(TestTarget, tokio::sync::oneshot::Sender<()>)>;

#[cfg(test)]
pub(super) type CompletionSender =
    tokio::sync::mpsc::UnboundedSender<tokio::sync::oneshot::Sender<()>>;

#[cfg(test)]
pub(super) struct TestTarget {
    pub websocket: String,
    pub id: chromiumoxide::cdp::browser_protocol::target::TargetId,
}

// Ein eigener Steuerkanal räumt den Kontext auch bei blockierter JS-Schleife auf.
// Abbruch eines Renderauftrags wartet dafür nicht auf den nächsten Browserstart.
struct ContextCleanup {
    websocket: String,
    retired: Arc<AtomicBool>,
    context: Option<chromiumoxide::cdp::browser_protocol::browser::BrowserContextId>,
    target: Option<chromiumoxide::cdp::browser_protocol::target::TargetId>,
}
impl Drop for ContextCleanup {
    fn drop(&mut self) {
        if let Some(context) = self.context.take() {
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                let websocket = self.websocket.clone();
                let target = self.target.take();
                let retired = self.retired.clone();
                runtime.spawn(async move {
                    let result = tokio::time::timeout(
                        Duration::from_secs(5),
                        super::intercept::dispose_context(&websocket, context, target),
                    )
                    .await;
                    if !matches!(result, Ok(Ok(()))) {
                        retired.store(true, Ordering::Release);
                    }
                });
            }
        }
    }
}

pub async fn render(
    browser: &Browser,
    url: &str,
    opts: &RenderOpts,
    launch: &super::LaunchOpts,
    retired: Arc<AtomicBool>,
    #[cfg(test)] targets: Option<TargetSender>,
    #[cfg(test)] completions: Option<CompletionSender>,
) -> Result<RenderedPage, RenderError> {
    // Eigene Kontexte isolieren Speicher und Cookies paralleler Seiten.
    // Auch nach einer harten Zeitgrenze wird der Kontext aufgeräumt.
    let context = tokio::time::timeout(
        Duration::from_secs(5),
        browser.create_browser_context(
            CreateBrowserContextParams::builder()
                .dispose_on_detach(true)
                .build(),
        ),
    )
    .await
    .map_err(|_| RenderError::Crashed("Browser antwortet nicht".into()))?
    .map_err(|e| RenderError::Crashed(e.to_string()))?;
    let mut cleanup = ContextCleanup {
        websocket: browser.websocket_address().clone(),
        retired: retired.clone(),
        context: Some(context.clone()),
        target: None,
    };
    let budget = if opts.page_timeout_ms > 0 {
        opts.page_timeout_ms as u64
    } else {
        opts.response_timeout_ms as u64
            + opts.max_wait_ms() as u64
            + opts.screenshot.resize_wait_ms as u64
            + 5_000
    };
    let budget = opts.snippets.page_budget_ms(budget);
    let work = async {
        browser
            .execute(
                SetDownloadBehaviorParams::builder()
                    .behavior(SetDownloadBehaviorBehavior::Deny)
                    .browser_context_id(context.clone())
                    .events_enabled(true)
                    .build()
                    .map_err(protocol)?,
            )
            .await
            .map_err(protocol)?;
        for name in ["notifications", "geolocation"] {
            browser
                .execute(
                    SetPermissionParams::builder()
                        .permission(PermissionDescriptor::new(name))
                        .setting(PermissionSetting::Denied)
                        .browser_context_id(context.clone())
                        .build()
                        .map_err(protocol)?,
                )
                .await
                .map_err(protocol)?;
        }
        let page = browser
            .new_page(
                CreateTargetParams::builder()
                    .url("about:blank")
                    .browser_context_id(context.clone())
                    .build()
                    .map_err(protocol)?,
            )
            .await
            .map_err(|e| RenderError::Crashed(e.to_string()))?;
        cleanup.target = Some(page.target_id().clone());
        let mut crashed =
            super::intercept::TargetWatch::start(browser.websocket_address(), page.target_id())
                .await?;
        let run = async {
            #[cfg(test)]
            if let Some(targets) = &targets {
                let (resume, ready) = tokio::sync::oneshot::channel();
                let target = TestTarget {
                    websocket: browser.websocket_address().clone(),
                    id: page.target_id().clone(),
                };
                if targets.send((target, resume)).is_ok() {
                    let _ = ready.await;
                }
            }
            run(&page, browser.websocket_address(), url, opts, launch).await
        };
        tokio::select! {
            biased;
            _ = crashed.wait() => Err(RenderError::Crashed(url.into())),
            result = run => result,
        }
    };
    let result = tokio::time::timeout(Duration::from_millis(budget), work)
        .await
        .unwrap_or_else(|_| Err(RenderError::Timeout(url.into())));
    #[cfg(test)]
    if let Some(completions) = completions {
        let (resume, ready) = tokio::sync::oneshot::channel();
        if completions.send(resume).is_ok() {
            let _ = ready.await;
        }
    }
    // Ein eigener Steuerkanal schließt auch Tabs mit blockierter JS-Schleife.
    // Erst ein gescheiterter Kontextabbau zieht die gesamte Generation zurück.
    let disposed = tokio::time::timeout(
        Duration::from_secs(5),
        super::intercept::dispose_context(&cleanup.websocket, context, cleanup.target.take()),
    )
    .await;
    cleanup.context = None;
    if !matches!(disposed, Ok(Ok(()))) {
        retired.store(true, Ordering::Release);
    }
    result
}

async fn metrics(page: &Page, opts: &RenderOpts, size: (u32, u32)) -> Result<(), RenderError> {
    page.execute(
        SetDeviceMetricsOverrideParams::builder()
            .width(size.0)
            .height(size.1)
            .device_scale_factor(opts.device_scale_factor)
            .mobile(opts.mobile)
            .screen_width(size.0)
            .screen_height(size.1)
            .build()
            .map_err(protocol)?,
    )
    .await
    .map_err(protocol)?;
    page.execute(SetTouchEmulationEnabledParams::new(opts.touch))
        .await
        .map_err(protocol)?;
    Ok(())
}
async fn eval(page: &Page, expression: &str) -> Result<Value, RenderError> {
    page.evaluate(expression)
        .await
        .map_err(protocol)?
        .into_value()
        .map_err(protocol)
}

/// Engine navigation can replace the execution context between a load event
/// and a DOM read. Retry only that transient CDP error, in the same tab.
pub(super) async fn read_document<T, F, Fut>(
    opts: &RenderOpts,
    mut read: F,
) -> Result<T, RenderError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, RenderError>>,
{
    for attempt in 0..3 {
        let result = read().await;
        let context_lost = opts.retry_document_context
            && matches!(&result, Err(RenderError::Protocol(detail)) if detail.contains("Cannot find context with specified id") || detail.contains("Execution context was destroyed"));
        if !context_lost || attempt == 2 {
            return result;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    unreachable!("bounded context retry")
}
async fn document_height(page: &Page) -> Result<u32, RenderError> {
    Ok(eval(page, "Math.max(document.documentElement.scrollHeight, document.body ? document.body.scrollHeight : 0)").await?.as_u64().unwrap_or(1).clamp(1,8192) as u32)
}
async fn run(
    page: &Page,
    ws: &str,
    url: &str,
    opts: &RenderOpts,
    launch: &super::LaunchOpts,
) -> Result<RenderedPage, RenderError> {
    if opts.capture_cookie_assignments {
        page.evaluate_on_new_document("(() => { const d = Object.getOwnPropertyDescriptor(Document.prototype, 'cookie'); const writes = []; Object.defineProperty(window, '__openspiderCookieWrites', {value:writes}); if (d?.set) Object.defineProperty(Document.prototype, 'cookie', {get:d.get, set(value) { d.set.call(this,value); writes.push(String(value)); }}); })()").await.map_err(protocol)?;
    }
    if opts.disable_cookies {
        page.evaluate_on_new_document("Object.defineProperty(Document.prototype, 'cookie', {get: () => '', set: () => {}}); if (typeof CookieStore !== 'undefined') { CookieStore.prototype.set = () => Promise.resolve(); CookieStore.prototype.delete = () => Promise.resolve(); }").await.map_err(protocol)?;
    }
    if !opts.login_storage.is_empty() {
        page.evaluate_on_new_document(crate::login::storage_script(&opts.login_storage)?)
            .await
            .map_err(protocol)?;
    }
    metrics(page, opts, opts.viewport).await?;
    if let Some(ua) = &opts.user_agent {
        page.set_user_agent(ua.clone()).await.map_err(protocol)?;
    }
    if opts.request_identity.is_some() || opts.accept_language.is_some() {
        let preferences = opts.accept_language.as_deref().unwrap_or("");
        let languages = preferences
            .split(',')
            .filter_map(|p| p.split(';').next())
            .map(str::trim)
            .filter(|p| !p.is_empty() && *p != "*")
            .collect::<Vec<_>>();
        if let Some(language) = languages.first() {
            page.execute(
                chromiumoxide::cdp::browser_protocol::emulation::SetLocaleOverrideParams::builder()
                    .locale(*language)
                    .build(),
            )
            .await
            .map_err(protocol)?;
        }
        let ua = match &opts.user_agent {
            Some(ua) => ua.clone(),
            None => eval(page, "navigator.userAgent")
                .await?
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        };
        page.execute(
            chromiumoxide::cdp::browser_protocol::network::SetUserAgentOverrideParams::builder()
                .user_agent(ua)
                .accept_language(languages.join(","))
                .build()
                .map_err(protocol)?,
        )
        .await
        .map_err(protocol)?;
    }
    page.execute(SetExtraHttpHeadersParams::new(Headers::new(json!(
        opts.headers
    ))))
    .await
    .map_err(protocol)?;
    page.execute(SetBypassServiceWorkerParams::new(true))
        .await
        .map_err(protocol)?;
    // Registrierungen ebenfalls verhindern: Bypass allein erlaubt Worker-Nebeneffekte.
    page.evaluate_on_new_document("if ('serviceWorker' in navigator) { Object.defineProperty(ServiceWorkerContainer.prototype, 'register', {value: () => Promise.reject(new DOMException('Service workers disabled', 'NotAllowedError'))}); }").await.map_err(protocol)?;
    if opts.idle.is_some() {
        super::quiet::observe(page).await?;
    }
    if !opts.cookies.is_empty() {
        let cookies = opts
            .cookies
            .iter()
            .map(|cookie| {
                let mut param = CookieParam::new(&cookie.name, &cookie.value);
                param.domain = cookie.domain.clone();
                param.url = cookie.domain.is_none().then(|| url.to_owned());
                if opts.return_cookies {
                    if let Some(domain) = cookie.domain.as_ref().filter(|d| !d.starts_with('.')) {
                        param.domain = None;
                        param.url = Some(format!(
                            "{}://{domain}/",
                            if cookie.secure { "https" } else { "http" }
                        ));
                    }
                }
                param.path = cookie.path.clone();
                param.secure = Some(cookie.secure);
                param.http_only = Some(cookie.http_only);
                param.expires = cookie.expires.map(|seconds| {
                    chromiumoxide::cdp::browser_protocol::network::TimeSinceEpoch::new(
                        seconds as f64,
                    )
                });
                param
            })
            .collect::<Vec<_>>();
        page.execute(SetCookiesParams::new(cookies))
            .await
            .map_err(protocol)?;
    }
    let capture = Capture::start(page, opts.js_error_reporting).await?;
    let mut load = page
        .event_listener::<EventLoadEventFired>()
        .await
        .map_err(protocol)?;
    let mut committed = page
        .event_listener::<EventFrameNavigated>()
        .await
        .map_err(protocol)?;
    let intercept = Intercept::start(ws, page, url, opts, launch, capture.data.clone()).await?;
    capture.begin_navigation();
    let start = Instant::now();
    // Page.navigate verwenden: Page.goto wartet auf die Idle-Heuristik von
    // chromiumoxide, statt auf das von CRAWL-080 geforderte load-Ereignis.
    let navigate = || async {
        match page.execute(NavigateParams::new(url)).await {
            Ok(nav) => {
                if let Some(error) = nav.result.error_text {
                    return Err(protocol(error));
                }
                Ok(true)
            }
            // CommandFuture in chromiumoxide 0.9 hat eine feste 30-Sekunden-Grenze.
            // Die Navigation läuft in Chrome weiter; unser Antwort-Timeout gilt
            // auch für konfigurierte Werte oberhalb von 30 Sekunden.
            Err(chromiumoxide::error::CdpError::Timeout) => Ok(false),
            Err(error) => Err(protocol(error)),
        }
    };
    let navigation = async {
        match intercept.main_document() {
            // CRAWL-078 (addendum 14.12.2026): the browser loads the main document itself. Its
            // response must arrive within the first half of the response timeout; otherwise the
            // page is navigated again with the replayed engine response, which needs no network
            // for the main document, in the remaining half. Both share the one response timeout.
            Some(main) => {
                let browser_share = Duration::from_millis(u64::from(opts.response_timeout_ms) / 2);
                let first = tokio::time::timeout(browser_share, async {
                    if navigate().await? {
                        // A committed navigation has had its response: nothing to wait for.
                        main.committed();
                    } else {
                        main.settled().await;
                    }
                    Ok::<_, RenderError>(())
                })
                .await;
                match first {
                    Ok(result) => result?,
                    Err(_) if main.replay() => {
                        tracing::info!(url, "browser main document not received in time; rendering the engine response");
                        // Chromium aborts a second navigation to the same URL while the first is
                        // pending (net::ERR_ABORTED); stop the first one explicitly. chromiumoxide
                        // still tracks its own navigation, so the new one uses an own CDP session.
                        page.execute(StopLoadingParams::default())
                            .await
                            .map_err(protocol)?;
                        capture.restart_navigation();
                        super::intercept::navigate(ws, page.target_id(), url).await?;
                    }
                    // Judged meanwhile: the running navigation continues.
                    Err(_) => {}
                }
            }
            None => {
                navigate().await?;
            }
        }
        load.next()
            .await
            .ok_or_else(|| RenderError::Crashed("Tab geschlossen".into()))?;
        Ok::<_, RenderError>(())
    };
    let loaded = match tokio::time::timeout(
        Duration::from_millis(opts.response_timeout_ms.into()),
        navigation,
    )
    .await
    {
        Ok(result) => {
            if capture.data.lock().expect("capture").proxy_auth_failed {
                return Err(RenderError::ProxyAuthentication);
            }
            result?;
            true
        }
        Err(_) => false,
    };
    // CRAWL-095/CRAWL-080: Ohne Antwort innerhalb des Antwort-Timeouts gibt es noch
    // kein Dokument dieser URL. StopLoading ließe sonst about:blank als Ergebnis zurück.
    if !loaded
        && !std::iter::from_fn(|| committed.next().now_or_never().flatten())
            .any(|event| event.frame.parent_id.is_none() && !event.frame.url.starts_with("about:"))
    {
        return Err(RenderError::Timeout(url.into()));
    }
    let load_ms = start.elapsed().as_millis() as u32;
    let load_end = Instant::now();
    let deadline = load_end + Duration::from_millis(opts.max_wait_ms().into());
    capture.data.lock().expect("capture").console_until_ms =
        Some(load_ms as u64 + opts.max_wait_ms() as u64);
    if loaded && opts.device != Device::Fixed {
        let height = read_document(opts, || document_height(page)).await?;
        metrics(page, opts, (opts.viewport.0, height)).await?;
    }
    let (wait_result, wait_ms) = match opts.idle {
        Some(idle) if loaded => super::quiet::wait(page, &capture, idle, load_end.into()).await,
        // CRAWL-150: Ohne `load` gibt es keine Ruhe; es gilt die Obergrenze.
        idle => {
            tokio::time::sleep_until(deadline.into()).await;
            let result = match idle {
                Some(_) => WaitResult::MaxReached,
                None => WaitResult::Fixed,
            };
            (result, opts.max_wait_ms())
        }
    };
    if opts.idle.is_some() {
        capture.data.lock().expect("capture").console_until_ms =
            Some(u64::from(load_ms) + u64::from(wait_ms));
    }
    if !loaded {
        page.execute(StopLoadingParams::default())
            .await
            .map_err(protocol)?;
    }
    let snippets = crate::snippets::run(page, &opts.snippets).await?;
    let dom_html = read_document(opts, || async { page.content().await.map_err(protocol) }).await?;
    let final_url = read_document(opts, || eval(page, "location.href"))
        .await?
        .as_str()
        .unwrap_or(url)
        .to_owned();
    // Navigation timing refers to the document load, unlike location.href after pushState.
    let navigation_url = read_document(opts, || {
        eval(
            page,
            "performance.getEntriesByType('navigation')[0]?.name || null",
        )
    })
    .await?
    .as_str()
    .map(str::to_owned);
    let cookie_assignments: Vec<String> =
        read_document(opts, || eval(page, "window.__openspiderCookieWrites || []"))
            .await?
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
    let image_values = read_document(opts, || eval(page, "Array.from(document.images, img => { const r=img.getBoundingClientRect(); return {url:img.currentSrc || img.src,w:img.naturalWidth,h:img.naturalHeight,dw:Math.round(r.width),dh:Math.round(r.height),visible:r.bottom>0 && r.right>0 && r.top<innerHeight && r.left<innerWidth}; })")).await?;
    let mut images: Vec<_> = image_values
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| {
            (
                v["url"].as_str().unwrap_or_default().to_owned(),
                ImageRenderFacts {
                    real_w: v["w"].as_u64().filter(|n| *n > 0).map(|v| v as u32),
                    real_h: v["h"].as_u64().filter(|n| *n > 0).map(|v| v as u32),
                    display_w: v["dw"].as_u64().map(|v| v as u32),
                    display_h: v["dh"].as_u64().map(|v| v as u32),
                    in_viewport: v["visible"].as_bool(),
                    bytes: None,
                },
            )
        })
        .collect();
    let resource_images = resource_images(page, opts).await?;
    let non_content_image_urls = read_document(opts, || eval(page,
        r#"Array.from(document.querySelectorAll('link[rel~="icon"],meta[property="og:image"]'), e => {try{return new URL(e.href || e.content,document.baseURI).href;}catch{return '';}})"#
    )).await?.as_array().into_iter().flatten().filter_map(|v|v.as_str().map(str::to_owned)).collect();
    let mut screenshot_tiles = Vec::new();
    let screenshot_start = Instant::now();
    if opts.screenshots {
        let mut size = opts.screenshot.size.unwrap_or(opts.viewport);
        // Breite vor der Höhenmessung setzen (responsives Layout).
        metrics(page, opts, size).await?;
        if opts.screenshot.fit_content {
            size.1 = document_height(page).await?;
            metrics(page, opts, size).await?;
        }
        tokio::time::sleep(Duration::from_millis(opts.screenshot.resize_wait_ms.into())).await;
        let mut params = CaptureScreenshotParams::builder()
            .format(match opts.screenshot.format {
                ScreenshotFormat::Png => CaptureScreenshotFormat::Png,
                ScreenshotFormat::Jpeg => CaptureScreenshotFormat::Jpeg,
            })
            .capture_beyond_viewport(false)
            .from_surface(true);
        if opts.screenshot.format == ScreenshotFormat::Jpeg {
            params = params.quality(opts.screenshot.jpeg_quality);
        }
        let result = page.execute(params.build()).await.map_err(protocol)?;
        let bytes = BASE64_STANDARD
            .decode(AsRef::<[u8]>::as_ref(&result.result.data))
            .map_err(protocol)?;
        screenshot_tiles.push(ScreenshotTile {
            tile: 0,
            data: bytes,
            width: (size.0 as f64 * opts.device_scale_factor).round() as u32,
            height: (size.1 as f64 * opts.device_scale_factor).round() as u32,
        });
    }
    let screenshot_ms = if opts.screenshots {
        screenshot_start.elapsed().as_millis() as u32
    } else {
        0
    };
    let cookies: Option<Vec<super::Cookie>> = if opts.return_cookies && !opts.disable_cookies {
        Some(
            super::intercept::cookies(ws, page.target_id())
                .await?
                .into_iter()
                .map(|c| super::Cookie {
                    name: c.name,
                    value: c.value,
                    domain: Some(c.domain),
                    path: Some(c.path),
                    secure: c.secure,
                    http_only: c.http_only,
                    expires: (!c.session).then_some(c.expires as i64),
                })
                .collect(),
        )
    } else {
        None
    };
    let accessibility = if opts.accessibility {
        Some(crate::axe::audit(page).await?)
    } else {
        None
    };
    drop(intercept);
    let mut data = capture.data.lock().expect("capture");
    data.console.sort_by_key(|e| e.timestamp_ms);
    for (url, facts) in &mut images {
        facts.bytes = data
            .network
            .iter()
            .rev()
            .find(|r| &r.url == url && r.status > 0)
            .map(|r| r.bytes);
    }
    Ok(RenderedPage {
        snippets,
        accessibility,
        body_network: Some(data.body_network()),
        cookie_assignments,
        cookies,
        navigation_url,
        dom_html,
        final_url,
        console: std::mem::take(&mut data.console),
        console_dropped: data.dropped,
        blocked: std::mem::take(&mut data.blocked),
        network: std::mem::take(&mut data.network),
        screenshot_tiles,
        timings: RenderTimings {
            load_ms,
            wait_ms,
            screenshot_ms,
            total_ms: start.elapsed().as_millis() as u32,
        },
        wait_result,
        load_timed_out: !loaded,
        images,
        resource_images,
        non_content_image_urls,
    })
}

/// Collect CSS references from computed styles without changing the serialized DOM.
async fn resource_images(
    page: &Page,
    opts: &RenderOpts,
) -> Result<Vec<os_model::ImageInstance>, RenderError> {
    let values = read_document(opts, || eval(page, r#"(() => {
      const path = e => { const parts=[]; while(e && e.nodeType===1) {
        const name=e.localName; let n=1; for(let p=e.previousElementSibling;p;p=p.previousElementSibling) if(p.localName===name)n++;
        parts.unshift(name+'['+n+']'); e=e.parentElement;
      } return '/'+parts.join('/'); };
      const rows=[]; const seen=new Set();
      for(const e of document.querySelectorAll('*')) {
        for(const pseudo of [null,'::before','::after']) {
          const style=getComputedStyle(e,pseudo);
          for(const value of [style.backgroundImage,style.content]) {
            for(const match of value.matchAll(/url\(["']?([^"')]+)["']?\)/g)) {
              let url; try {url=new URL(match[1],document.baseURI).href;} catch {continue;}
              if(!/^https?:/.test(url))continue;
              const key=url+'\n'+path(e);
              if(seen.has(key))continue;
              seen.add(key);rows.push({url,path:path(e)});
            }
          }
        }
      }
      return rows;
    })()"#)).await?;
    Ok(values
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let url = v["url"].as_str()?.to_string();
            Some(os_model::ImageInstance {
                src_raw: url.clone(),
                resolved: Some(url),
                source: os_model::ImageSource::Css,
                xpath: v["path"].as_str().unwrap_or_default().into(),
                origin: os_model::LinkOrigin::RenderedHtml,
                ..Default::default()
            })
        })
        .collect())
}
