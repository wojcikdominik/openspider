# Speed page (M2-U13)
config-speed-desc = The thread count takes effect immediately, even while the crawl is running. All other speed settings need a pause.
config-sec-speed-parallel = Parallel requests
config-sec-speed-rate = Request rate
config-f-speed-threads = Max. threads
config-f-speed-max-per-host = Max. simultaneous connections per host
config-f-speed-connections-per-host = Connections per host
config-e-speed-connections-per-host-auto = Automatic (as many as threads, at most 6)
config-hint-connections-per-host = Separate TCP connections per host. With HTTP/1.1 each connection carries one request at a time.
config-f-speed-auto = Adjust the thread count automatically
config-f-speed-max-urls-per-sec = Max. URLs per second
config-f-speed-adaptive-throttle = Slow down automatically when the server is overloaded
config-hint-rate = Decimal numbers are allowed, for example 0.5 for one request every 2 seconds.
config-unlimited-rate = Not limited
config-threads-high = { $threads } threads put heavy load on the server. Make sure the site can handle it.
config-sec-speed-unresponsive = Hosts that do not respond
config-f-speed-unresponsive-enabled = Pause a host when it stops responding
config-hint-unresponsive-enabled = Its URLs then wait instead of being saved as "no response". Other hosts keep running.
config-f-speed-unresponsive-after-s = Time without a response (seconds)
config-f-speed-unresponsive-min-failures = Minimum failures in a row
config-f-speed-unresponsive-auto-resume = Check and resume automatically
config-f-speed-unresponsive-probe-interval-s = First check after (seconds)
config-hint-unresponsive-probe-interval = The interval doubles after each failed check, up to 600 seconds.
config-f-speed-unresponsive-max-pause-min = Maximum pause (minutes)
config-hint-unresponsive-max-pause = After that, the crawl gives up on the host and saves its waiting URLs as "no response". 0 = unlimited.
