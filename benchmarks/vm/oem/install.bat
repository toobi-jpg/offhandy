@echo off
rem Windows runs this once, as administrator, at the end of its own installation.
mkdir C:\lab\logs 2>nul
cd /d C:\OEM
start /wait "" python.exe /quiet InstallAllUsers=1 PrependPath=1 Include_test=0 Include_launcher=1
start /wait "" msiexec /i node.msi /qn /norestart
start /wait "" msiexec /i chrome.msi /qn /norestart
netsh advfirewall firewall add rule name="lab runner" dir=in action=allow protocol=TCP localport=7777
powercfg /change monitor-timeout-ac 0
powercfg /change standby-timeout-ac 0
powercfg /hibernate off
sc config wuauserv start= disabled
powershell -NoProfile -ExecutionPolicy Bypass -File normal.ps1
reg add "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run" /v labrunner /t REG_SZ /d "\"C:\Program Files\Python312\pythonw.exe\" C:\OEM\runner.py" /f
start "" "C:\Program Files\Python312\pythonw.exe" C:\OEM\runner.py
