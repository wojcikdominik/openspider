## "Recheck errors" (CRAWL-131, UI-114)
recheck-action = Recheck Errors…
recheck-title = Recheck errors
recheck-intro = Requests the error pages of this crawl again and, if you want, the pages that link to them.
recheck-none = This crawl has no error pages. There is nothing to check.
recheck-groups = Error pages
recheck-group-clientErrors = 4xx errors ({ $count })
recheck-group-serverErrors = 5xx errors ({ $count })
recheck-group-noResponse = No response ({ $count })
recheck-linking = Linking pages per error
recheck-linking-none = None
recheck-linking-ten = 10
recheck-linking-fifty = 50
recheck-linking-all = All
recheck-linking-hint = A corrected link is only noticed on pages that are requested again.
recheck-counting = Counting URLs…
recheck-urls = { $count ->
    [one] { $shown } URL will be requested.
   *[other] { $shown } URLs will be requested.
}
recheck-start = Start check

recheck-blocked-no-crawl = No crawl is open.
recheck-blocked-running = The crawl is still running. Pause or stop it, then check.
recheck-blocked-read-only = The crawl file is open read-only.
recheck-blocked-serp = No URLs are requested in SERP mode.
recheck-blocked-busy = Another operation is already changing URLs of this crawl.
recheck-blocked-other-crawl = The crawl this dialog was opened for is no longer open.

recheck-running = Rechecking errors
recheck-cancelling = Cancelling…

recheck-summary-title = Errors rechecked
recheck-summary-checked = { $count ->
    [one] { $shown } error page checked.
   *[other] { $shown } error pages checked.
}
recheck-result-fixed = Fixed
recheck-result-unlinked = No longer linked
recheck-result-failing = Still failing
recheck-linking-unchecked = Linking pages were not checked, so it is not certain whether an error is no longer linked.
recheck-incomplete = { $count ->
    [one] For { $shown } error page, not all linking pages were checked because of the chosen limit.
   *[other] For { $shown } error pages, not all linking pages were checked because of the chosen limit.
}
recheck-cancelled = { $count ->
    [0] Cancelled. All error pages were checked, but not all linking pages.
    [one] Cancelled. { $shown } error page was not checked and keeps its old data.
   *[other] Cancelled. { $shown } error pages were not checked and keep their old data.
}
recheck-cancelled-early = Cancelled before any page was requested. Nothing was changed.
recheck-failed = The check failed. Data that was already replaced stays valid.
