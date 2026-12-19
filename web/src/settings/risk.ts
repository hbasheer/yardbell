export type RiskRule = { reason: string; patterns: string[]; except?: string[] }
export type RiskRules = { big_lines: number; high: RiskRule[] }

// One rule per line, as Settings shows them: "reason: pattern, pattern, !left out".
export function riskText(rules: RiskRules) {
  return rules.high.map((r) => `${r.reason}: ${[...r.patterns, ...(r.except || []).map((e) => `!${e}`)].join(', ')}`).join('\n')
}

export function riskRules(text: string): RiskRule[] {
  return text
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line, i) => {
      const at = line.indexOf(':')
      if (at < 1) throw new Error(`High-risk files, line ${i + 1}: write what it is, a colon, then the patterns`)
      const items = line
        .slice(at + 1)
        .split(',')
        .map((p) => p.trim())
        .filter(Boolean)
      const except = items
        .filter((p) => p.startsWith('!'))
        .map((p) => p.slice(1).trim())
        .filter(Boolean)
      return { reason: line.slice(0, at).trim(), patterns: items.filter((p) => !p.startsWith('!')), ...(except.length ? { except } : {}) }
    })
}
