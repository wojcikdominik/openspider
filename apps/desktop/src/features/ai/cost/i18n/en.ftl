ai-cost-title = Cost and budget
ai-cost-field-placeholder = Cost: – / – USD
ai-cost-field-tooltip = Loading the cost status
ai-cost-field = Cost: { $spent } / { $budget } USD
ai-cost-field-unlimited = Cost: { $spent } USD (unlimited)
ai-cost-tip-ai = AI: { $amount } USD
ai-cost-tip-reserved = Open reservations: { $amount } USD
ai-cost-tip-warning = Warning threshold reached ({ $percent } % of the crawl budget)

## Dialog "Cost estimate" (AI-012)
ai-estimate-title = Cost estimate
ai-estimate-open = Show cost estimate
ai-estimate-section-ai = AI
ai-estimate-section-sum = Section total
ai-estimate-no-tasks = No AI tasks are planned for this run.
ai-estimate-yes = yes
ai-estimate-no = no ({ $reason })
ai-estimate-endpoint-missing = Endpoint { $endpoint } is not set up on this computer
ai-estimate-total = Total (low / expected / high)
ai-estimate-budget = Crawl budget
ai-estimate-consumed = Consumed
ai-estimate-remaining = Remaining budget
ai-estimate-unlimited = unlimited
ai-estimate-confirm-hint = The expected cost is above the confirmation threshold ({ $threshold } USD) or above half of the remaining budget. No AI request is sent without "Start".
ai-estimate-halted = A response exceeded its reservation. Paid requests only start again once a budget is raised.
ai-estimate-start = Start
ai-estimate-cancel = Cancel

## Images (AI-012, AI-026)
ai-estimate-images = Images will be reloaded: { $images } from { $hosts } hosts, about { $size } MB
ai-estimate-images-rough = Image tokens are a rough estimate

## Requests ohne bekannten Preis (AI-013, Nachtrag 22.12.2026)
ai-cost-unknown-suffix = + unknown
ai-cost-plus-unknown = { $amount } + unknown
ai-estimate-requests = { $count ->
    [one] 1 request
   *[other] { $count } requests
}
ai-estimate-no-limit = The budget does not limit this task
ai-estimate-unpriced = At least one task runs without a known price. For custom endpoints, only the maximum number of requests per run from their settings applies. Models in Ollama’s cloud are billed through your Ollama account, without a maximum. No AI request is sent until you choose “Start”.
