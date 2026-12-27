ai-segments-open = Create segments from question…
ai-segments-title = Create segments from question
ai-segments-help = Creates one segment for each selected value. New answers update the assignment without a new crawl.
ai-segments-question = Question
ai-segments-values = Values
ai-segments-value = { $name } ({ $urls } URLs)
ai-segments-none = There are no answers to this question yet.
ai-segments-order = The new segments are added to the end of the list. Existing segments take precedence.
ai-segments-ok = Create segments
ai-segments-added = { $count ->
    [one] 1 segment created.
   *[other] { $count } segments created.
}
ai-segments-skipped = Not created because the name is already in use or too long: { $names }
ai-segments-failed = Segments not created: { $detail }
