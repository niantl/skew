# P0-T5: Claude Code permission rules

- **Claim:** the deny rules in `.claude/settings.json` are active and refuse what they name.
- **Status:** PASS for the exact forms below. Other spellings are NOT VERIFIED.
- **Environment:** Claude Code 2.1.357, 2026-12-25 about 05:00Z; control at 05:30Z; forced-push
  rules at about 05:45Z. Commit: uncommitted.
- **Raw output:** the messages below, copied from the session. No separate raw file exists.

| Action, harmless even if allowed | Result |
|---|---|
| Bash: `docker system prune --help` | `Permission to use Bash with command docker system prune --help has been denied.` |
| Read: a file that doesn't exist in `~/skew-sealed/` | `File is in a directory that is denied by your permission settings.` |
| Write: `bench/results/deny-test.txt` | `File is in a directory that is denied by your permission settings.` |
| Control, Bash: `docker network ls` | Allowed, exit 0 |

The first control, `docker system --help`, hung and was stopped.

## Forced pushes

Tried from a disposable repository in a temporary folder, whose only remote was another local folder. It couldn't contact
GitHub even if a rule had failed. All five were refused with `Permission to use Bash with command ... has been denied.`

| Command | Result |
|---|---|
| `git push --force` | Refused |
| `git push -f` | Refused |
| `git push origin main -f` | Refused |
| `git push origin +main` | Refused |
| `git -C <folder> push --force-with-lease origin main` | Refused |
| Control: `git push origin main` to the local remote | Allowed, exit 0 |

**Syntax checked against the official documentation** (<https://code.claude.com/docs/en/permissions>,
<https://code.claude.com/docs/en/skills>, read 2026-12-25): file rules must be `Read(...)` or `Edit(...)`, because
`Write(path)` isn't matched; `//` starts an absolute path and `/` a path in the project; deny rules win over allow rules.

**Limit:** rules match the text of a command. Another spelling, such as a full path to the program, isn't caught.
They reduce accidents and aren't a security boundary.
