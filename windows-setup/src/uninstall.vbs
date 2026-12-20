' INZONE's uninstaller: a short script rather than a second copy of the
' installer. It is launched from Settings › Apps (see the registry entry the
' installer writes) and removes shortcuts, the app folder and, if you say so,
' your browsing data too.
Option Explicit
Dim fso, sh, dir, delData
Set fso = CreateObject("Scripting.FileSystemObject")
Set sh = CreateObject("WScript.Shell")
dir = fso.GetParentFolderName(WScript.ScriptFullName)
If MsgBox("Remove INZONE from this PC?", vbYesNo + vbQuestion, "INZONE") <> vbYes Then WScript.Quit
delData = (MsgBox("Also delete browsing data (history, bookmarks, cookies)?", vbYesNo + vbQuestion, "INZONE") = vbYes)
sh.Run "taskkill /IM inzone.exe /F", 0, True
On Error Resume Next
sh.RegDelete "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\INZONE\"
fso.DeleteFile sh.ExpandEnvironmentStrings("%APPDATA%") & "\Microsoft\Windows\Start Menu\Programs\INZONE.lnk", True
fso.DeleteFile sh.ExpandEnvironmentStrings("%USERPROFILE%") & "\Desktop\INZONE.lnk", True
If delData Then
  fso.DeleteFolder sh.ExpandEnvironmentStrings("%APPDATA%") & "\INZONE", True
  fso.DeleteFolder sh.ExpandEnvironmentStrings("%LOCALAPPDATA%") & "\INZONE", True
End If
On Error Goto 0
' This script lives in the folder being removed, so the deletion waits for it
' to exit, then takes the whole folder away.
sh.Run "cmd /c timeout /t 2 >nul & rmdir /s /q """ & dir & """", 0, False
MsgBox "INZONE has been removed.", vbInformation, "INZONE"
