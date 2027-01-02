## Pausing hosts that do not respond (CRAWL-149)
status-waiting-hosts = Paused – no response
host-pause-next = Host paused: { $host } is not responding (for { $since }, next check in { $next } s)
host-pause-checking = Host paused: { $host } is not responding (for { $since }, checking now)
host-pause-manual = Host paused: { $host } is not responding (for { $since }, no automatic checks)
host-pause-count = { $count } hosts paused
host-pause-banner = { $host } is not responding. { $count ->
    [one] 1 URL is waiting.
   *[other] { $count } URLs are waiting.
}
host-pause-banner-many = { $count } hosts are not responding. Their URLs are waiting.
host-pause-banner-all = The crawl is on hold until a host responds again.
host-pause-menu = Paused hosts
host-pause-check = Check Now
host-pause-resume = Resume
host-pause-giveUp = Give Up on Host
host-pause-check-host = Check now: { $host }
host-pause-resume-host = Resume: { $host }
host-pause-giveUp-host = Give up on host: { $host }
err-crawl-not-running = The crawl is no longer running.
