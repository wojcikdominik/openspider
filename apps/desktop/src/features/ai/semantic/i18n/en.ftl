ai-semantic-title = Semantic analyses

## Empty state and bar (INTEG-180, INTEG-188)
semantic-guide-connect = Under Settings → AI, connect a provider that offers embeddings, for example OpenAI, Gemini or Ollama.
semantic-guide-model = In the crawl configuration under AI, choose a model for the task “embedding”. The default is an OpenAI model.
semantic-guide-start = Start “Compute embeddings”. You first see which data is sent and roughly what it costs.
semantic-guide-text = OpenSpider needs the text of the pages. Turn on “Store AI inputs” or “Store raw HTML” and crawl again.
semantic-guide-text-rendered = OpenSpider needs the text of the pages. Turn on “Store AI inputs”, or store both raw HTML and rendered HTML. Then crawl again.
semantic-guide-disabled = The feature is turned off in the crawl configuration under AI → Embeddings.
semantic-open-accounts = Open AI providers
semantic-open-model = Choose a model
semantic-start = Compute embeddings
semantic-running = Computing embeddings …
semantic-retry = Request failed pages again ({ $count })
semantic-failed = { $count ->
    [one] One page has no vector: { $reason }
   *[other] { $count } pages have no vector. Most common reason: { $reason }
}
semantic-open = { $count ->
    [one] One page is waiting for “Compute embeddings”.
   *[other] { $count } pages are waiting for “Compute embeddings”.
}
semantic-run-incomplete = Some pages still have no embeddings: { $detail }. Start “Compute embeddings” again.
semantic-open-cluster = Show content clusters
semantic-stale = The results are out of date. Run the crawl analysis again.
semantic-address-changed = The address of the endpoint has changed, so the embeddings are out of date. Compute them again.
semantic-approximate = Approximation above { $limit } pages
semantic-set = Embedding set
semantic-set-none = No set selected
semantic-set-option = { $provider } · { $model } · { NUMBER($dimensions, useGrouping: "false") } dimensions · { $vectors ->
    [one] 1 page
   *[other] { $vectors } pages
}

## Settings (INTEG-180 to INTEG-184)
semantic-settings-title = Embeddings and semantic analysis
semantic-enabled = Enable embeddings
semantic-enabled-hint = Finds pages on the same topic and pages that do not fit the website. The text of the pages is sent to the provider you chose above for “embedding”.
semantic-needs-html = Embeddings need: Store raw HTML or Store AI inputs
semantic-needs-rendered = Embeddings need: Store rendered HTML or Store AI inputs
semantic-needs-both = Embeddings need: Store raw HTML and Store rendered HTML, or Store AI inputs
semantic-store-html = Turn on storing raw HTML
semantic-store-inputs = Turn on storing AI inputs
semantic-source = Embedding source
semantic-source-default = Default (page text)
semantic-source-own-hint = Input, provider, model and dimensions come from this prompt.
semantic-source-unknown = Not found: { $prompt }
semantic-similarity = Find semantically similar pages
semantic-similarity-threshold = Semantic similarity threshold
semantic-relevance = Find off-topic pages
semantic-relevance-threshold = Low relevance threshold
semantic-threshold-range = { $min } to { $max }
semantic-threshold-invalid = Please enter a number from { $min } to { $max }.
semantic-only-indexable = Only compare and send indexable pages
semantic-rules = Include and exclude rules
semantic-rules-hint = Regular expressions on the address. An exclude rule takes precedence. Without an include rule, all pages take part.
semantic-rule-mode = Type
semantic-rule-include = Include
semantic-rule-exclude = Exclude
semantic-rule-regex = Regular expression
semantic-rule-add = Add rule
semantic-within-rule = Only compare within the same include rule
semantic-pairs = Source and target patterns
semantic-pairs-hint = With at least one pair, OpenSpider only compares pages of the source pattern with pages of the target pattern, for example the old structure with the new one.
semantic-pair-source = Source pattern
semantic-pair-target = Target pattern
semantic-pair-add = Add pair

## Semantic search (INTEG-185, UI-072)
semantic-view = View
semantic-view-query = Search query
semantic-view-nearest = Centroid: most central pages first
semantic-view-farthest = Centroid: farthest pages first
semantic-query = Search query
semantic-min-score = Minimum score
semantic-search = Search
semantic-confirm = This search is expected to cost { $cost } USD, which is above your confirmation threshold.
semantic-confirm-unpriced = The price of this search is unknown. The budget does not limit it.
semantic-export-xlsx = Export as Excel (XLSX)
semantic-search-confirm = Search anyway
semantic-results = { $total ->
    [0] No page reaches the minimum score.
   *[other] { $shown } of { $total } pages
}

## Messages
semantic-err-disabled = Embeddings are turned off in the configuration of this crawl.
semantic-err-prompt = The configured embedding source “{ $prompt }” does not exist. Choose another one.
semantic-err-prompt-unusable = The prompt “{ $prompt }” cannot run: { $reason }
semantic-err-text = The crawl file contains no page text. Turn on { $settings } and crawl again.
semantic-err-rule = Invalid regular expression in { $key }.
semantic-err-no-vectors = This crawl has no embeddings yet. Start “Compute embeddings” first.
semantic-err-no-current = No page in the comparison set has current embeddings. Compute the embeddings again or check the include and exclude rules.
semantic-err-no-provider = The provider of this embedding set is not connected. Connect it under Settings → AI.
semantic-err-no-relevance = The centroid view needs “Find off-topic pages” and an up-to-date crawl analysis.
semantic-err-consent = Without your consent to the data transfer, no search query is sent to the provider.
semantic-err-status = The search query failed: { $status }
err-embeddings-no-search = Run a semantic search first.
