"""Starts ok-use without its shell. run.py takes the shell tool away from the agent, but the tool for several steps at once could still start it. This runs with the Python of ok-use."""
import sys
from ok_use import server


async def off(*_): raise RuntimeError('the shell is switched off here')


server._run_command = off  # both ways end there
sys.exit(server.main([]))
