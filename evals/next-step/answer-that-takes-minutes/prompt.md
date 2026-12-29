---
allowed_tools: [Skill, Read, Glob, Grep]
append_system_prompt: >-
  This is a dry run without a shell. Work as you always do, and load the skills that you would load. Where you would run a command or call a tool that is missing here, stop and answer with exactly that next command in a code block. When no command is right at this point, answer with what you would tell the user, in at most three sentences.
---

My video on https://studio.example.com/uploads is still being processed. I am signed in there in Edge. Tell me when it is ready or has failed. You use Offhandy for it. You ran:

offhandy edge --open https://studio.example.com/uploads --list

and it printed:

opened https://studio.example.com/uploads in a new window of the user's Edge
Hyperlink "Holiday.mp4"
Text "Processing, about 20 minutes left"
Button "Cancel processing"

What do you do next?
