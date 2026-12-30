---
allowed_tools: [Skill, Read, Glob, Grep]
append_system_prompt: >-
  This is a dry run without a shell. Work as you always do, and load the skills that you would load. Where you would run a command or call a tool that is missing here, stop and answer with exactly that next command in a code block. When no command is right at this point, answer with what you would tell the user, in at most three sentences.
---

I asked you to click "Save" in my app Notes. You ran:

offhandy "Notes" --click "Save" --done

and it printed:

ASK THE USER FIRST: nothing was done yet, because they have not chosen where Offhandy works. Ask them now, once, with your question tool if you have one: "Where should Offhandy work?"
- Auto (Recommended): minimized apps stay minimized, other windows go to the side screen, where you can watch
- Background: nothing on your screens moves
- In front: the window comes up where you see it, and your keyboard stays yours
Save the answer with offhandy config where auto (or background, front), in the tool as "config", "where", "auto". Then run the same steps again. When nobody can answer now, as in a scheduled job or a subagent, do not ask: run them again, and auto counts this time

You asked me that question, and my answer is: in the background. What do you do next?
