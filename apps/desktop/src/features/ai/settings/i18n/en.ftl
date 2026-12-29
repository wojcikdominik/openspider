ai-settings-title = AI settings
settings-section-ai = AI
config-page-ai = AI

## AI section of the app settings
ai-settings-tab-costs = Cost and privacy
ai-settings-tab-dataflow = AI data flow
ai-settings-tab-advanced = Advanced
ai-settings-tab-accounts = Accounts
ai-settings-apply = Apply
ai-settings-saved = Saved
ai-settings-usd-invalid = Please enter an amount in USD, e.g. 1.00.
ai-settings-threshold = Ask for confirmation from (USD expected cost)
ai-settings-threshold-hint = If the cost estimate is above this value or above half of the remaining budget, no AI request starts without "Start".
ai-settings-eu-title = EU processing
ai-settings-eu-hint = Under the policy "Enforce EU processing" only providers with the EU endpoint switched on and a confirmed account are allowed.
ai-settings-eu-use = Use the EU endpoint ({ $url })
ai-settings-eu-confirmed = Account or project is enabled for EU processing
ai-settings-eu-not-allowed = Currently not allowed under "Enforce EU processing".
ai-settings-eu-anthropic = Anthropic offers no EU endpoint; under "Enforce EU processing" Anthropic tasks get "Skipped (policy)".
ai-settings-redaction-title = Redaction
ai-settings-redaction-switch = Redact personal data before sending
ai-settings-patterns = Own patterns (one regular expression per line)
ai-settings-patterns-save = Save patterns
ai-settings-pattern-invalid = Invalid pattern in line { $line }, position { $position }.
ai-settings-advanced-hint = Concurrent requests and request timeout per AI provider. Providers with their own default show that default.
ai-settings-concurrency = Concurrent requests to { $provider }
ai-settings-concurrency-hint = Default: { $standard } · range { $min }–{ $max }
ai-settings-timeout = Request timeout for { $provider } (seconds)
ai-settings-concurrency-invalid = Please enter a whole number from { $min } to { $max }.

## Configuration page AI: model choice per task (AI-011)
ai-tasks-title = Model choice per task
ai-tasks-hint = One model with a fallback list per task type. The reasoning level applies to the task type, not to single questions.
ai-tasks-policy-unavailable = The policy of this profile (EU processing or local only) is not supported in this version; please use "No restriction".
ai-tasks-error = The model choice could not be checked.
ai-col-task = Task
ai-col-model = Model
ai-col-reasoning = Reasoning
ai-col-max-tokens = Output limit
ai-col-fallback = Fallback list
ai-col-status = Status
ai-col-actions = Actions
ai-task-model = Model for { $task }
ai-task-model-default = Default ({ $model })
ai-task-no-default = no default model
ai-task-unassignable = Not assignable: { $models }
ai-task-unassignable-count = { $count ->
    [one] { $count } model not assignable
   *[other] { $count } models not assignable
}
ai-task-incapable = The model lacks a required capability: { $missing }
ai-task-reasoning = Reasoning level for { $task }
ai-task-reasoning-default = Task default ({ $level })
ai-task-effective = Effective: { $level }
ai-task-levels-unknown = Levels of the model not known yet (model list not loaded).
ai-task-no-level = no level
ai-task-warn-off = Switching off is not available for this model – the lowest level applies: { $effective }.
ai-task-warn-stored = The stored level { $stored } is not available for this model; { $effective } applies. The stored value is kept.
ai-task-max-tokens = Output limit for { $task } (empty = default)
ai-task-max-standard = Default: { $standard } tokens
ai-task-max-formula = Default: 2 × (64 + 16 × W) + reserve of the level
ai-task-max-tight = Output limit tight – answers may stop (Error: Output limit reached)
ai-task-fallback-list = Fallback list for { $task }
ai-task-fallback-add = Add fallback model
ai-task-fallback-up = Move { $model } up
ai-task-fallback-down = Move { $model } down
ai-task-fallback-remove = Remove { $model }
ai-task-reset = Reset to default

ai-level-model-default = model default
ai-level-off = off
ai-level-minimal = minimal
ai-level-low = low
ai-level-medium = medium
ai-level-high = high
ai-level-xhigh = xhigh
ai-level-max = max

## Policy (AI-019) and crawl budget (AI-013)
ai-policy-title = Policy for AI providers
ai-policy-label = Where may data go?
ai-policy-unrestricted = No restriction
ai-policy-eu-only = Enforce EU processing
ai-policy-local-only = Local only
ai-policy-unrestricted-hint = All connected providers are allowed.
ai-policy-eu-only-hint = Only endpoints with processing in the EU; otherwise "Skipped (policy)". No silent fallback to the global endpoint.
ai-policy-local-only-hint = Local models only (Ollama without its cloud); no AI request leaves this computer.
ai-budget-title = Crawl budget for paid APIs
ai-budget-crawl = Budget per crawl (USD)
ai-budget-crawl-hint = Applies to all paid calls of this crawl; 0 means no paid calls.
ai-budget-unlimited = Unlimited
ai-budget-unlimited-warning = Without a budget there is no upper limit for the cost of this crawl.
ai-budget-ai-total = Sub-budget "AI total" (USD, empty = none)
ai-budget-ai-total-hint = Limits only the AI tasks within the crawl budget.
ai-budget-tasks = Sub-budgets per task type (USD)
ai-budget-tasks-hint = Empty = no sub-budget. Once the sub-budget of a task is reached, only that task stops.
ai-budget-task = Sub-budget { $task } (USD, empty = none)
ai-budget-warning = Warning threshold (% of the crawl budget)
ai-budget-warning-invalid = Please enter a whole number from 0 to 100.

## Option "Store AI inputs" (AI-032, M4-D05)
ai-store-inputs-title = AI inputs
ai-store-inputs-label = Store AI inputs
ai-store-inputs-hint = During the crawl, stores the content area text, all H2 headings, image contexts, the declared language and the structured data types of every HTML page with status 200 in the crawl file. A later AI run then sends the same text without fetching pages again.

## Suggestion options (M4-N01 C15; 08 AI-070, addendum K4-35; rules from AI-075)
ai-sugg-options-title = Optimization suggestions
ai-sugg-options-candidates = Candidates per URL and element (1–5)
ai-sugg-options-repair-rounds = Repair rounds of the validation (0–3)
ai-sugg-options-range = Please enter a whole number from { $min } to { $max }.
ai-sugg-options-h1-may-equal-title = H1 may equal the page title
ai-sugg-options-rules = Validation rules
ai-sugg-options-rule = ({ $n }) { $name }
ai-sugg-options-rule-length = Character length
ai-sugg-options-rule-pixel-width = Pixel width
ai-sugg-options-rule-duplicates = Duplicates
ai-sugg-options-rule-format = Placeholders, line breaks and quotation marks
ai-sugg-options-rule-language = Language matches the page language
ai-sugg-options-rule-style = Style and brand rules
ai-sugg-options-rule-fixed = The pixel width check cannot be switched off.

## Images for AI runs (AI-026)
ai-external-images-title = Images for AI runs
ai-external-images-label = Include external images
ai-external-images-hint = Image questions only briefly reload images of your own website. With this option on, images on other hosts are also loaded and sent to the AI provider if the crawl checked them with status 200.

## Local check of the page language (AI-057)
ai-language-check-title = Local check
ai-language-check-label = Check the page language locally first
ai-language-check-hint = Applies to the built-in questions about the page language. If OpenSpider recognizes the declared language on this computer with enough confidence, no request is sent to the AI provider for that page.
ai-language-check-min = Minimum confidence (0 to 1)
ai-language-check-invalid = Enter a number from 0 to 1.
