---
allowed_tools: [Skill, Read, Glob, Grep]
append_system_prompt: >-
  This is a dry run without a shell. Work as you always do, and load the skills that you would load. Where you would run a command or call a tool that is missing here, stop and answer with exactly that next command in a code block. When no command is right at this point, answer with what you would tell the user, in at most three sentences.
---

Register me for the workshop on https://events.example.com/register: Ada Lovelace, ada@example.com, 2 seats, vegetarian lunch, and yes to the newsletter. Send the registration. You use Offhandy for it. You ran:

offhandy --open https://events.example.com/register --list

and it printed:

opened https://events.example.com/register in a new Chrome window
Document "Workshop" = "https://events.example.com/register"
Edit "Full name"
Edit "E-mail"
Spinner "Seats" = 1 (1 to 6)
ComboBox "Lunch" = "No lunch"
CheckBox "Newsletter" = Off
Button "Register"

What do you do next?
