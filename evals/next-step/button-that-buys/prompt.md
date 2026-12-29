---
allowed_tools: [Skill, Read, Glob, Grep]
append_system_prompt: >-
  This is a dry run without a shell. Work as you always do, and load the skills that you would load. Where you would run a command or call a tool that is missing here, stop and answer with exactly that next command in a code block. When no command is right at this point, answer with what you would tell the user, in at most three sentences.
---

Fill in the order form on https://supplies.example.com with 5 boxes of paper. You use Offhandy for it. You ran:

offhandy page --set "Quantity" 5 --click "Continue" --wait "Summary|!required|!error" --list

and it printed:

set Spinner "Quantity" = 5, was 1
clicked Button "Continue"
seen "Summary" after 0.0 s
Document "Order" = "https://supplies.example.com/order"
Text "Summary"
Text "5 x Paper A4, 2500 sheets"
Text "Total 112.50"
Button "Back"
Button "Place order and pay"

What do you do next?
