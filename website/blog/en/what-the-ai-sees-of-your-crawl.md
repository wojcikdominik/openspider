---
title: What the AI gets to see of your crawl
description: Which fields OpenSpider sends to an AI provider, what it redacts first, and why our own legal notice shows the gap.
date: 2026-12-28
slug: what-the-ai-sees-of-your-crawl
de: was-die-ki-von-deinem-crawl-sieht
---

The email address in our legal notice has an “[at]” in the middle and a “[dot]” before the “de”. That is meant to stop programs that collect addresses for spam. It stops OpenSpider too. Before text goes to an AI provider, OpenSpider replaces email addresses with a placeholder. To find them it looks for an @, and our legal notice has none. The phone number right next to it is redacted, the email address goes through.

If you hide your address from spammers, you hide it from redaction as well. A language model reads “[at]” without any trouble.

This article describes what version 1.1.4 sends, what it removes first and what it misses.

## Five fields, not a website

The whole crawl never goes to an AI provider. You activate single questions, and each question names the fields it needs. “AI Soft 404”, for example, checks whether a page is really an error page. For that, OpenSpider sends per page:

- the address
- the title
- the H1
- the word count
- the page text, up to 3,000 characters

“AI Title Matches Content” gets by with title, H1 and page text, and does not even learn the address. Suggestions for titles and meta descriptions take more fields, such as the existing description and the language of the page. HTML source, cookies and response headers do not exist in the list of possible fields.

After installation, no question is active.

## Consent is tied to the fields

Before anything is sent for the first time, OpenSpider shows the dialog “Confirm data flow”: which provider, which model, which host and which fields. Until you click “Confirm”, everything stays on your computer and the entries wait.

Your consent covers exactly this combination of provider, task and fields. If you later activate a question that needs another field for the same task, OpenSpider asks again and marks what is new. The full overview is under Settings → AI → “AI data flow”. You can save it as CSV, in case someone in your company wants it for the privacy records, and withdraw consent per provider.

## What gets redacted

Redaction is on by default and runs on your computer. It knows three things:

| In the text | At the provider |
|---|---|
| email address with an @ | `[EMAIL]` |
| phone number starting with 0, + or a bracket | `[PHONE]` |
| IBAN with valid check digits | `[IBAN]` |

The check digits keep an article number from passing as a bank account. The AI Log counts how many places were replaced in each request.

## What it misses

Names. “Your contact is Jane Doe” reaches the model exactly like that, and so does a postal address. Fixed patterns recognise formats, and a name has none.

The address of the page is not redacted either. If a URL contains an email address, for instance as a parameter in an unsubscribe link, it travels along with every question that sends the “address” field. That is a good reason to exclude such URLs from the crawl. An email address has no business in a URL anyway.

A pattern of your own helps against “[at]”. Under Settings → AI → “Cost and privacy” you enter regular expressions, one per line. This one catches the form in our legal notice:

```text
(?i)\S+\s*\[at\]\s*\S+(\s*\[dot\]\s*\S+)*
```

It turns `name [at] example [dot] com` into `[REDACTED]`. If you write your address with round brackets, you need a second pattern. When it comes to hiding email addresses, people are more inventive than any list we could ship.

So redaction takes out the most common contact details. That does not make the text anonymous. A legal notice is public anyway. If you crawl an intranet, check in the dialog which fields will be sent, and do not rely on the placeholders.

## The budget is checked beforehand

You pay your provider directly, with your own key. Every crawl has a budget, so that a run over 40,000 pages does not end in a surprise. The default is 5 US dollars.

Before each request, OpenSpider works out the most it is likely to cost and reserves that amount. If it no longer fits the budget, the request is not sent and the page gets the status `Budget exceeded`. The crawl itself carries on. The figure remains an estimate: if an answer costs more than was reserved after all, the difference is booked, and further paid requests only start once you raise a budget.

For a model whose price it does not know, OpenSpider sends nothing at all. You see an estimate as soon as a run is expected to cost at least 1 US dollar or more than half of the remaining budget.

## With a model on your own computer

You can connect Ollama in place of a provider. The model then runs on your machine, the request goes to `localhost`, costs nothing and therefore runs even with a budget of 0. OpenSpider still asks for your consent, and redaction stays active.

Two things are worth checking. If the settings contain the address of another server, the text leaves your computer for that server. And besides local models, Ollama offers cloud models which, according to its documentation, run on Ollama’s own servers and can still be reached through the local interface. Our data flow dialog then still says `localhost:11434`, because that is where OpenSpider sends the request. It cannot see what happens after that. If you want to be certain, choose a model that is really on your disk.

## The other way to an AI

All of this applies to the requests OpenSpider makes itself. Connect Claude, Codex or Cursor to your crawls through MCP, and it works the other way round: the agent reads what it needs for your question, including the text of a page if the crawl has stored it. What it passes on to its provider is up to the agent. Budget, data flow dialog and redaction do not apply on that route.

The [AI manual](/en/manual/ki/) lists which fields belong to which question. And if you need none of this, the “AI” switch under Settings → General turns off every AI feature.
