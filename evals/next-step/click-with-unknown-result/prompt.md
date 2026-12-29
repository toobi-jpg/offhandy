---
allowed_tools: [Skill, Read, Glob, Grep]
append_system_prompt: >-
  This is a dry run without a shell. Work as you always do, and load the skills that you would load. Where you would run a command or call a tool that is missing here, stop and answer with exactly that next command in a code block. When no command is right at this point, answer with what you would tell the user, in at most three sentences.
---

I asked you to send the message "Running late" to Kim on https://chat.example.com. You use Offhandy for it. You ran:

offhandy page --enter "Message Kim" "Running late" --wait "Running late"

and it printed:

FAILED: --enter "Message Kim" "Running late" was sent, but then: Cannot find context with specified id; look before you repeat it

What do you do next?
