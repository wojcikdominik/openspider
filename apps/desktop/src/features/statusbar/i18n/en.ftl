status-mode = Mode: { $mode }
status-idle = Ready
status-running = Running
status-finishing = Finishing crawl
status-finishing-locked = All requests have finished and OpenSpider is only writing the end of the crawl to the crawl file. There is nothing left to pause or stop.
status-paused = Paused
status-paused-merging = Paused – merging file
status-stopped-merging = Stopped – merging file
status-completed = Completed
status-incomplete = Interrupted
status-failed = Failed
status-analysis = Analysis running
status-limit = Limit reached
status-throttled = Throttled
status-throttled-tooltip = { $count ->
    [one] The server rejected requests or asked for a pause (status code 429 or 503), so OpenSpider waits between requests to this host and speeds up again by itself as soon as the host responds normally. Affected host: { $hosts }
   *[other] The servers rejected requests or asked for a pause (status code 429 or 503), so OpenSpider waits between requests to these hosts and speeds up again by itself as soon as the hosts respond normally. Affected hosts: { $hosts }
}
status-rate = Current: { $value } URL/s
status-average = Average: { $value } URL/s
status-count = Done { $done } of { $total } ({ $percent } %)
status-queued = Remaining: { $value }
status-eta = Time remaining: { $value }
status-threads = Threads: { $value }
status-memory = Memory: { $used } / { $limit }
status-memory-warning = Low memory
status-memory-paused = Paused due to low memory
status-file = Crawl file: { $value }
status-mcp-off = MCP: off
status-mcp-ready = MCP: ready (port { $port })
status-mcp-client = MCP: connected ({ $count } client)
status-mcp-clients = MCP: connected ({ $count } clients)
status-details = Statistics
status-elapsed = Elapsed: { $value }
status-response = Average response time: { $value } s
status-end-reason = Completion reason: { $value }
status-step-link_score = Link Score
status-step-canonicals = Canonicals
status-mcp-settings = MCP settings

u35-card-count = { $done } / { $total } URLs
u35-card-rate = { $value } URLs/s
u35-card-elapsed = Elapsed: { $value }
u35-card-eta = Remaining: { $value }
status-sitemap-relative = relative sitemap entry without a start URL: { $entry }
status-sitemap-invalid = invalid sitemap entry: { $entry }
