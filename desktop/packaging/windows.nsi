; The per-user installer of Stellarr Desktop. Build it from desktop/packaging
; once target/dist holds the executable and the licence files (README.md).
Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
; No file dates in the installer, so the same files give the same installer.
SetDateSave off

!include FileFunc.nsh
!include LogicLib.nsh
!include Sections.nsh

!ifndef DIST
    !define DIST "..\target\dist"
!endif
!ifndef OUTFILE
    !define OUTFILE "${DIST}\Stellarr-Setup-x64.exe"
!endif
; The version the executable carries, which is its crate's version.
!getdllversion "${DIST}\stellarr-desktop.exe" EXE_
!define VERSION "${EXE_1}.${EXE_2}.${EXE_3}"
!define APP "Stellarr Desktop"
!define EXE "stellarr-desktop.exe"
!define PUBLISHER "Stellarr"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\StellarrDesktop"
; What the app itself writes: starting with Windows, and the identity its
; notifications show.
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define AUMIDKEY "Software\Classes\AppUserModelId\Stellarr.Desktop"

Name "${APP}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
Icon "icons\stellarr.ico"
UninstallIcon "icons\stellarr.ico"
BrandingText "${APP} ${VERSION}"

Page instfiles
PageEx un.components
    ComponentText "$(Leaving)" "$(AlsoRemove)" ""
PageExEnd
UninstPage instfiles

; Windows picks the user's language among these, or the first.
LoadLanguageFile "${NSISDIR}\Contrib\Language files\English.nlf"
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Polish.nlf"
LoadLanguageFile "${NSISDIR}\Contrib\Language files\German.nlf"

LangString Running ${LANG_ENGLISH} "${APP} is running. Close it and choose Retry."
LangString Running ${LANG_POLISH} "Aplikacja ${APP} jest uruchomiona. Zamknij ją i wybierz Ponów próbę."
LangString Running ${LANG_GERMAN} "${APP} läuft noch. Schließen Sie die App und wählen Sie Wiederholen."
LangString Leaving ${LANG_ENGLISH} "${APP} will be removed from this computer. Your settings and the encryption keys kept on this computer stay unless you tick the box. Without the keys, encrypted conversations ask for your recovery code again."
LangString Leaving ${LANG_POLISH} "Aplikacja ${APP} zostanie usunięta z tego komputera. Ustawienia i klucze szyfrowania zapisane na tym komputerze zostaną, chyba że zaznaczysz pole. Bez kluczy zaszyfrowane rozmowy znów poproszą o kod odzyskiwania."
LangString Leaving ${LANG_GERMAN} "${APP} wird von diesem Computer entfernt. Ihre Einstellungen und die auf diesem Computer gespeicherten Schlüssel bleiben erhalten, wenn Sie das Kästchen nicht ankreuzen. Ohne die Schlüssel fragen verschlüsselte Unterhaltungen wieder nach Ihrem Wiederherstellungscode."
LangString AlsoRemove ${LANG_ENGLISH} "Also remove:"
LangString AlsoRemove ${LANG_POLISH} "Usuń również:"
LangString AlsoRemove ${LANG_GERMAN} "Außerdem entfernen:"
LangString Data ${LANG_ENGLISH} "My settings and encryption keys"
LangString Data ${LANG_POLISH} "Moje ustawienia i klucze szyfrowania"
LangString Data ${LANG_GERMAN} "Einstellungen und Schlüssel zur Verschlüsselung"

VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductName" "${APP}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileDescription" "${APP} Setup"
VIAddVersionKey /LANG=${LANG_ENGLISH} "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "LegalCopyright" "Copyright (c) 2026 Arkazzae. MIT License."

; A running copy keeps its executable open, so it cannot be replaced or
; removed. Wait ten seconds for one that is closing, then ask; a silent run
; gives up instead and fails.
!macro WAIT_FOR_EXIT un
Function ${un}WaitForExit
    StrCpy $1 0
    ${Do}
        ${IfNot} ${FileExists} "$INSTDIR\${EXE}"
            Return
        ${EndIf}
        ClearErrors
        FileOpen $0 "$INSTDIR\${EXE}" a
        ${IfNot} ${Errors}
            FileClose $0
            Return
        ${EndIf}
        IntOp $1 $1 + 1
        ${If} $1 < 20
            Sleep 500
        ${ElseIf} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Running)" /SD IDCANCEL IDCANCEL`
            Abort "$(Running)"
        ${Else}
            StrCpy $1 0
        ${EndIf}
    ${Loop}
FunctionEnd
!macroend
!insertmacro WAIT_FOR_EXIT ""
!insertmacro WAIT_FOR_EXIT "un."

; With /PREPARE the installer unpacks the app into the folder /D= names and
; changes nothing else: so a running app makes its next version ready
; (crates/updater).
Var Prepare
Function .onInit
    StrCpy $Prepare 0
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/PREPARE" $1
    ${IfNot} ${Errors}
        StrCpy $Prepare 1
    ${EndIf}
FunctionEnd

; What the app came in, told to it as the other packages do.
!tempfile PACKAGED
!appendfile /CHARSET=UTF8 /RawNL "${PACKAGED}" "format=installer$\n"

Section
    SetOutPath "$INSTDIR"
    ${If} $Prepare == 0
        Call WaitForExit
    ${EndIf}
    File "${DIST}\${EXE}"
    File "/oname=packaged" "${PACKAGED}"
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
    File "CSSPARSER.txt"
    File "TRANSLATE.txt"
    File "FFMPEG.txt"
    ; Video runs FFmpeg from beside the app; windows.ps1 copies it when built.
!if /FileExists "${DIST}\ffmpeg.exe"
    File "${DIST}\ffmpeg.exe"
!endif
    File "..\..\web\public\fonts\OFL.txt"
!ifdef ENGINE
    ; The activity engine: the helper (CEF's bootstrap, the helper's library
    ; and chrome_elf.dll) and its licences beside the app, and CEF's runtime
    ; from the build folder in engine\, none of an older one left.
    File "${DIST}\stellarr-engine-helper.exe"
    File "${DIST}\stellarr-engine-helper.dll"
    File "${DIST}\chrome_elf.dll"
    File "${DIST}\CEF-LICENSE.txt"
    File "${DIST}\CHROMIUM-CREDITS.html"
    RMDir /r "$INSTDIR\engine"
    SetOutPath "$INSTDIR\engine"
    File /r "${ENGINE}\*"
    SetOutPath "$INSTDIR"
!endif
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    ${If} $Prepare == 1
        Return
    ${EndIf}
    ; A version that stood ready is older than this one, or the same.
    RMDir /r "$INSTDIR\.update"
    ; Start only: the server's installer adds no shortcuts either.
    CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
    WriteRegStr HKCU "${REGKEY}" "DisplayName" "${APP}"
    WriteRegStr HKCU "${REGKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${REGKEY}" "Publisher" "${PUBLISHER}"
    WriteRegStr HKCU "${REGKEY}" "URLInfoAbout" "https://stellarr.online"
    WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\${EXE}"
    WriteRegStr HKCU "${REGKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${REGKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKCU "${REGKEY}" "EstimatedSize" $0
SectionEnd
!delfile "${PACKAGED}"

Section "-un.${APP}"
    Call un.WaitForExit
    Delete "$SMPROGRAMS\${APP}.lnk"
    Delete "$INSTDIR\${EXE}"
    Delete "$INSTDIR\packaged"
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
    Delete "$INSTDIR\CSSPARSER.txt"
    Delete "$INSTDIR\TRANSLATE.txt"
    Delete "$INSTDIR\FFMPEG.txt"
    Delete "$INSTDIR\ffmpeg.exe"
    Delete "$INSTDIR\OFL.txt"
    Delete "$INSTDIR\stellarr-engine-helper.exe"
    Delete "$INSTDIR\stellarr-engine-helper.dll"
    Delete "$INSTDIR\chrome_elf.dll"
    Delete "$INSTDIR\CEF-LICENSE.txt"
    Delete "$INSTDIR\CHROMIUM-CREDITS.html"
    RMDir /r "$INSTDIR\engine"
    ; A new version that stands ready, or the one before.
    RMDir /r "$INSTDIR\.update"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${REGKEY}"
    ; A portable copy writes the same value, so only remove ours.
    ReadRegStr $0 HKCU "${RUNKEY}" "StellarrDesktop"
    ${If} $0 == '"$INSTDIR\${EXE}"'
        DeleteRegValue HKCU "${RUNKEY}" "StellarrDesktop"
    ${EndIf}
    ; A portable copy registers it again when it next starts.
    DeleteRegKey HKCU "${AUMIDKEY}"
SectionEnd

; Removes the app's own stellarr folder under BASE, with everything in it.
; BASE must be a full path, C:\... or \\server\..., and not a drive root, so
; an unknown folder never turns this into \stellarr or C:\stellarr.
!macro RemoveOwnFolder BASE
    StrCpy $0 "${BASE}"
    StrLen $1 $0
    StrCpy $2 $0 2 1
    StrCpy $3 $0 2
    ${If} $1 > 3
        ${If} $2 == ":\"
        ${OrIf} $3 == "\\"
            RMDir /r "$0\stellarr"
        ${EndIf}
    ${EndIf}
!macroend

; Voice and activity settings, each person's call settings, and the keys
; sealed to this Windows account.
Section /o "un.$(Data)" SEC_DATA
    !insertmacro RemoveOwnFolder "$APPDATA"
    !insertmacro RemoveOwnFolder "$LOCALAPPDATA"
SectionEnd

; /REMOVEDATA ticks the box, for a silent run.
Function un.onInit
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/REMOVEDATA" $1
    ${IfNot} ${Errors}
        !insertmacro SelectSection ${SEC_DATA}
    ${EndIf}
FunctionEnd
