# The image switches User Account Control off. A normal PC has it on, and its programs run without admin rights. Consent without a question, because nobody is there to answer.
$policy = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
Set-ItemProperty $policy EnableLUA 1; Set-ItemProperty $policy ConsentPromptBehaviorAdmin 0; Set-ItemProperty $policy PromptOnSecureDesktop 0
# Nothing may come to the front or change by itself during a run: updates of Windows and of the apps from the Store, OneDrive, the widgets, notifications, the tips of Windows and the lock screen.
$off = @{
    'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU' = @{ NoAutoUpdate = 1 }
    'HKLM:\SOFTWARE\Policies\Microsoft\WindowsStore' = @{ AutoDownload = 2 }
    'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Personalization' = @{ NoLockScreen = 1 }
    'HKLM:\SOFTWARE\Policies\Microsoft\Windows\OneDrive' = @{ DisableFileSyncNGSC = 1 }
    'HKLM:\SOFTWARE\Policies\Microsoft\Dsh' = @{ AllowNewsAndInterests = 0 }
    'HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent' = @{ DisableWindowsConsumerFeatures = 1; DisableSoftLanding = 1 }
    'HKCU:\Software\Microsoft\Windows\CurrentVersion\PushNotifications' = @{ ToastEnabled = 0 }
}
# The endings of file names are visible: a tool that works with names has to know them.
Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced HideFileExt 0
foreach ($key in $off.Keys) { if (-not (Test-Path $key)) { New-Item -Force $key | Out-Null }; foreach ($name in $off[$key].Keys) { Set-ItemProperty $key $name $off[$key][$name] } }
