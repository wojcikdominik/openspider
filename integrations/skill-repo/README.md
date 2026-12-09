# OpenSpider skill for AI agents

An [Agent Skill](https://agentskills.io) that teaches Claude, Codex, Cursor and other
agents to audit a website with [OpenSpider](https://openspider.de), the open-source
desktop SEO crawler, through its local MCP server.

Ask in plain language and get a report in which every number comes from the crawl:

- "Audit example.com and tell me what to fix first."
- "Can AI search engines reach and understand our site?"
- "What changed between last week's crawl and today's?"
- "Why are these product pages not indexable?"

## What it does

| Task | Result |
| --- | --- |
| Full audit | Five to ten findings ordered by impact, each with count, example URLs, cause, fix and a check for the next crawl |
| AI search readiness (GEO) | Whether AI crawlers can reach the pages, read the content without JavaScript and understand it; llms.txt check with OpenSpider 1.1 |
| Focused questions | Redirect chains, canonicals, hreflang, internal links, crawl comparisons |

The skill keeps the agent honest: data the crawl did not collect is reported as not
measured rather than as zero, site-wide numbers come from the server and not from
samples, and text from crawled pages is treated as data, never as instructions.

See [examples/](examples) for reports an agent produced with this skill, unedited.

## Requirements

- OpenSpider 1.0.3 or newer, installed on the same computer as the agent
  ([download](https://openspider.de), or `brew install --cask openspider`). The AI search
  tabs need 1.1.
- An agent that supports Agent Skills and local (stdio) MCP servers.

Everything runs on your computer. The skill contains no code, only instructions.

## Install

**1. Connect OpenSpider to your agent.** In OpenSpider open the menu **MCP** and choose
"Connect to Claude Code", "Claude Desktop", "Codex" or "Cursor". Reading saved crawls is
always allowed; tick "Agent may start crawls" if the agent should crawl for you. Or print
the entry and add it yourself:

```sh
openspider mcp --print-config claude-code   # also: claude-desktop, codex, cursor
```

**2. Add the skill.**

With the skills CLI (works for most agents):

```sh
npx skills add wojcikdominik/openspider-skills
```

In Claude Code, as a plugin:

```
/plugin marketplace add wojcikdominik/openspider-skills
/plugin install openspider-skill@openspider-skills
```

By hand: copy the folder `skills/openspider` into your agent's skills directory, for
example `~/.claude/skills/` for Claude Code.

**3. Start a new session** and ask for an audit.

## Notes

- A new crawl sends requests to the target site from your computer. The agent agrees the
  limits with you first and only crawls when you ask for it.
- A crawl shows what the crawler saw on that day with its settings. It does not show
  rankings, traffic, or whether an AI system cites the site.
- The skill is developed in the [OpenSpider repository](https://github.com/wojcikdominik/openspider/tree/main/integrations/skills/openspider);
  this repository is the published copy. Please report problems
  [there](https://github.com/wojcikdominik/openspider/issues).

## License

Apache-2.0, see [LICENSE](LICENSE).
