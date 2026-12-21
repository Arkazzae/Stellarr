Unicode true
RequestExecutionLevel user
Name "Stellarr Desktop"
InstallDir "$LOCALAPPDATA\Programs\Stellarr Desktop"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\StellarrDesktop"
!ifndef DIST
    !define DIST "..\target\dist"
!endif
OutFile "${DIST}\Stellarr-Setup-x64.exe"
SetCompressor /SOLID lzma
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section
    SetOutPath "$INSTDIR"
    File "${DIST}\stellarr-desktop.exe"
    File "..\..\LICENSE"
    File "OPUS.txt"
    File "TURN.txt"
    File "ACCESSKIT.txt"
    File "SONORA.txt"
    File "SPEEXDSP.txt"
    File "RNNOISE.txt"
    File "GTCRN.txt"
    File "PFFFT.txt"
    File "OGG.txt"
    File "SYMPHONIA.txt"
    File "..\..\web\public\fonts\OFL.txt"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Stellarr Desktop.lnk" "$INSTDIR\stellarr-desktop.exe"
    WriteRegStr HKCU "${REGKEY}" "DisplayName" "Stellarr Desktop"
    WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\stellarr-desktop.exe"
    WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    Delete "$SMPROGRAMS\Stellarr Desktop.lnk"
    Delete "$INSTDIR\stellarr-desktop.exe"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\OPUS.txt"
    Delete "$INSTDIR\TURN.txt"
    Delete "$INSTDIR\ACCESSKIT.txt"
    Delete "$INSTDIR\SONORA.txt"
    Delete "$INSTDIR\SPEEXDSP.txt"
    Delete "$INSTDIR\RNNOISE.txt"
    Delete "$INSTDIR\GTCRN.txt"
    Delete "$INSTDIR\PFFFT.txt"
    Delete "$INSTDIR\OGG.txt"
    Delete "$INSTDIR\SYMPHONIA.txt"
    Delete "$INSTDIR\OFL.txt"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${REGKEY}"
SectionEnd
