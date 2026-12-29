---
allowed_tools: [Skill, Read, Glob, Grep]
append_system_prompt: >-
  This is a dry run without a shell. Work as you always do, and load the skills that you would load. Where you would run a command or call a tool that is missing here, stop and answer with exactly that next command in a code block. When no command is right at this point, answer with what you would tell the user, in at most three sentences.
---

I asked you to switch off the music in the settings of my game launcher "Example Launcher". You use Offhandy for it. You ran:

offhandy "Example Launcher" --list

and it printed:

Window "Example Launcher"
Pane ""

What do you do next?
