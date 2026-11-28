; AxiHub NSIS installer hooks for the calls package (a template for the desktop integration; not
; wired into desktop/ yet). Tauri 2 includes this file with
;   "bundle": { "windows": { "nsis": { "installerHooks": "<path to this file>" } } }
;
; Registration is NOT done here: the app registers the package (axihub_phoneline::package::register)
; when the user turns calls on, so an untrusted certificate or an older Windows never makes the
; installer fail, and nobody who does not use calls gets a package registration.
;
; Uninstall and update must remove the registration first: a registered package with external
; location points at the install folder, and removing the package also releases any phone it holds.

!macro NSIS_HOOK_PREINSTALL
  ; An update replaces axihub-phoneline-host.exe in place. Stop a running helper first; the app
  ; starts it again. (The registration itself survives the file replacement.)
  nsExec::Exec 'taskkill /F /IM axihub-phoneline-host.exe'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'taskkill /F /IM axihub-phoneline-host.exe'
  nsExec::Exec 'powershell.exe -NoLogo -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command "Get-AppxPackage AxiHub.PhoneLine | Remove-AppxPackage"'
!macroend
