ai-suggestions-title = AI suggestions
ai-suggestions-review-region = Review AI suggestions
ai-suggestions-review-title = Review suggestions
ai-suggestions-collapse = Collapse
ai-suggestions-expand = Expand
ai-suggestions-select-row = Select a URL in the table to review its suggestions.
ai-suggestions-loading = Loading suggestions …
ai-suggestions-none = There are no suggestions for this element yet.
ai-suggestions-element = Element
ai-suggestions-element-title = Title
ai-suggestions-element-meta_description = Meta Description
ai-suggestions-status = Status
ai-suggestions-provisional = provisional
ai-suggestions-review = Review status
ai-suggestions-review-open = Open
ai-suggestions-review-accepted = Accepted
ai-suggestions-review-edited = Edited
ai-suggestions-review-rejected = Rejected
ai-suggestions-current = Current value
ai-suggestions-empty = (empty)
ai-suggestions-accepted-value = Accepted value
ai-suggestions-edited-violations = Saved with violations
ai-suggestions-candidates = Candidates
ai-suggestions-candidate-n = Candidate { $n }
ai-suggestions-metrics = { $length } characters · { $px } px
ai-suggestions-valid = valid
ai-suggestions-invalid = invalid
ai-suggestions-edit-field = Edited text
ai-suggestions-accept = Accept
ai-suggestions-edit = Edit
ai-suggestions-save-edit = Accept edited
ai-suggestions-cancel-edit = Discard edit
ai-suggestions-reject = Reject
ai-suggestions-reset = Reset
ai-suggestions-not-accepted = No valid candidate – you can accept an edited value.
ai-suggestions-bulk = Accept candidate 1 for { $count } selected URLs
ai-suggestions-bulk-result = { $accepted } accepted, { $skipped } without a valid suggestion (stay open).
ai-suggestions-serp = SERP preview of the chosen candidate
ai-suggestions-serp-metrics = { $px } of { $max } px · truncated: { $truncated }
ai-suggestions-yes = yes
ai-suggestions-no = no
ai-suggestions-tooltip-output-limit = Output limit reached – raise max_tokens or lower the reasoning level (AI › Model choice)
ai-suggestions-violation-length-max = more than { $limit } characters
ai-suggestions-violation-length-min = fewer than { $limit } characters
ai-suggestions-violation-pixel_width-max = wider than { $limit } px
ai-suggestions-violation-pixel_width-min = narrower than { $limit } px
ai-suggestions-violation-empty = empty
ai-suggestions-violation-placeholder = unresolved placeholder
ai-suggestions-violation-line_break = line break
ai-suggestions-violation-quotes = wrapped in quotation marks
ai-suggestions-violation-duplicate_of = same as the value of { $arg }
ai-suggestions-violation-duplicate_candidate = same as the suggestion for { $arg }
ai-suggestions-violation-language = language { $arg } instead of the page language
## M4-V01c (08 AI-070, addendum 01.12.2026, K4-105): starting a suggestion run
ai-suggestions-start = Generate suggestions…
ai-suggestions-ctx-start = AI → Generate suggestions for selected URLs…
ai-suggestions-start-title = Generate suggestions
ai-suggestions-start-elements = Elements
ai-suggestions-start-scope = Scope
ai-suggestions-scope-default = Default (issue filters)
ai-suggestions-scope-selected = Selected URLs ({ $count })
ai-suggestions-scope-segment = Segment
ai-suggestions-scope-all = All indexable
ai-suggestions-start-segment = Segment
ai-suggestions-start-count = { $urls } URLs · { $entries } entries
ai-suggestions-start-counting = Counting entries …
ai-suggestions-start-no-element = Choose at least one element.
ai-suggestions-start-focus = Focus terms (CSV file, optional)
ai-suggestions-start-focus-done = { $imported } focus terms imported
ai-suggestions-start-focus-unknown = { $count } addresses not in the crawl
ai-suggestions-start-focus-failed = Focus file not imported: { $detail }
ai-suggestions-start-next = Next
ai-suggestions-start-cancel = Cancel
ai-suggestions-blocked-running = Suggestions can be generated after the crawl or while it is paused.
ai-suggestions-start-focus-invalid = The file has no valid "Address,Keyword" line with an address of this crawl; the existing focus terms are kept.

# M4-V02: H1 (AI-074), alt text (AI-073), image preview (AI-026), implementation check (AI-078)
ai-suggestions-element-h1 = Main heading (H1)
ai-suggestions-element-alt = Alt text
ai-suggestions-ctx-start-images = AI → Suggest alt texts for selected images…
ai-suggestions-start-count-images = { $images } images · { $entries } entries
ai-suggestions-start-count-mixed = { $pages } pages, { $images } images · { $entries } entries
ai-suggestions-start-images-hint = Alt texts apply per image. The AI sees the image itself; it is briefly loaded from the website for this and not stored.
ai-suggestions-start-excluded = { $count ->
    [one] 1 image is left out (SVG or larger than 20 MB).
   *[other] { $count } images are left out (SVG or larger than 20 MB).
}
ai-suggestions-length = { $length } characters
ai-suggestions-leave-empty = leave empty (alt="")
ai-suggestions-alt-missing = (no alt attribute)
ai-suggestions-alt-empty = (empty, alt="")
ai-suggestions-pages = Applies to
ai-suggestions-pages-count = { $count ->
    [one] 1 page
   *[other] { $count } pages
}
ai-suggestions-context-page = Context from
ai-suggestions-status-detail = Reason
ai-suggestions-decorative = Decorative
ai-suggestions-decorative-hint = The AI considers the image pure decoration. It can only be accepted individually, not in bulk.
ai-suggestions-bulk-images = Accept candidate 1 for { $count } selected images
ai-suggestions-bulk-decorative = { $count ->
    [one] 1 decorative image stays open, please review it individually.
   *[other] { $count } decorative images stay open, please review them individually.
}
ai-suggestions-violation-prefix = starts with “{ $arg }”
ai-suggestions-violation-filename = is only the file name
ai-suggestions-violation-same_as_title = same as the page title
ai-suggestions-image-show = Show image
ai-suggestions-image-hide = Hide image
ai-suggestions-image-alt = The selected image
ai-suggestions-image-loading = Loading image …
ai-suggestions-image-crawl-running = No images are loaded while the crawl is running.
ai-suggestions-image-robots = The image is blocked by robots.txt.
ai-suggestions-image-private-target = The image is on a private address and is not loaded.
ai-suggestions-image-auth = The image requires a login that is not available.
ai-suggestions-image-redirects = The redirect of the image is not followed.
ai-suggestions-image-timeout = The website did not respond in time.
ai-suggestions-image-connection = No connection to the image.
ai-suggestions-image-external = The image is on an external host. External images are switched off in the AI settings.
ai-suggestions-image-external-consent = The image is on an external host. This has not been confirmed under “Confirm data flow”.
ai-suggestions-image-http = The website responds with HTTP { $code }.
ai-suggestions-image-too-large = The image is too large.
ai-suggestions-image-too-small = The image is smaller than 10 pixels.
ai-suggestions-image-format = The image format is not supported.
ai-suggestions-impl-open = Check implementation…
ai-suggestions-impl-title = Check implementation against an earlier crawl
ai-suggestions-impl-previous = Earlier crawl with accepted suggestions
ai-suggestions-impl-no-crawl = There is no other saved crawl.
ai-suggestions-impl-run = Check
ai-suggestions-impl-close = Close
ai-suggestions-impl-busy = Comparing values …
ai-suggestions-impl-count = { $count ->
    [0] The earlier crawl contains no accepted suggestions.
    [one] 1 accepted suggestion checked
   *[other] { $count } accepted suggestions checked
}
ai-suggestions-impl-filter = Filter by implementation
ai-suggestions-impl-all = All
ai-suggestions-impl-implemented = Implemented
ai-suggestions-impl-not-implemented = Not implemented
ai-suggestions-impl-changed-differently = Changed differently
ai-suggestions-impl-url-not-found = URL not found
ai-suggestions-impl-url-not-available = URL not available
ai-suggestions-impl-col-address = Address
ai-suggestions-impl-col-element = Element
ai-suggestions-impl-col-accepted = Accepted value
ai-suggestions-impl-col-current = Current value
ai-suggestions-impl-col-status = Implementation
