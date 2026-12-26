; Game Tracker installer: the Dioxus CLI's default NSIS template, plus
;  - asks where to install, and remembers it for updates and later versions,
;  - removes any earlier installed copy of the app first, so copies don't pile up,
;  - asks you to close the app first if it's running,
;  - run with /S /UPDATE by the app itself (src/update.rs): waits for the app to
;    close, replaces it in place and opens the new one,
;  - uninstalling removes only the app's own files, since the folder is yours.
; Your games, backups and settings live elsewhere (your data folder and
; %APPDATA%\GameTracker), and nothing here touches them.

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"

; Basic installer attributes
Name "{{product_name}}"
OutFile "{{output_path}}"
Unicode true
{{#if install_mode_per_machine}}
!define USUAL_DIR "$PROGRAMFILES\{{product_name}}"
InstallDir "${USUAL_DIR}"
{{else}}
!define USUAL_DIR "$LOCALAPPDATA\Programs\{{product_name}}"
InstallDir "${USUAL_DIR}"
{{/if}}
; Where it's installed now, if it is. Updates go there too.
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"

; Request appropriate privileges
{{#if install_mode_per_machine}}
RequestExecutionLevel admin
{{else if install_mode_both}}
RequestExecutionLevel admin
{{else}}
RequestExecutionLevel user
{{/if}}

; Version information
VIProductVersion "{{version}}.0"
VIAddVersionKey "ProductName" "{{product_name}}"
VIAddVersionKey "FileVersion" "{{version}}"
VIAddVersionKey "ProductVersion" "{{version}}"
VIAddVersionKey "FileDescription" "{{short_description}}"
{{#if publisher}}
VIAddVersionKey "CompanyName" "{{publisher}}"
{{/if}}
{{#if copyright}}
VIAddVersionKey "LegalCopyright" "{{copyright}}"
{{/if}}

; MUI settings
!define MUI_ABORTWARNING
{{#if installer_icon}}
!define MUI_ICON "{{installer_icon}}"
{{/if}}
{{#if header_image}}
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "{{header_image}}"
{{/if}}
{{#if sidebar_image}}
!define MUI_WELCOMEFINISHPAGE_BITMAP "{{sidebar_image}}"
{{/if}}

; Pages
{{#if license}}
!insertmacro MUI_PAGE_LICENSE "{{license}}"
{{/if}}
!define MUI_PAGE_HEADER_TEXT "Choose where to install"
!define MUI_PAGE_HEADER_SUBTEXT "This is only for the app. Your games are kept in their own folder."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Game Tracker goes in the folder below. To use another one, press Browse.$\r$\n$\r$\nIf that folder already has other things in it, a {{product_name}} folder is made inside it."
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckFolder
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

; Uninstaller pages
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; Language
!insertmacro MUI_LANGUAGE "English"
{{#each additional_languages}}
!insertmacro MUI_LANGUAGE "{{this}}"
{{/each}}

; 1 when the app is updating itself.
Var Updating

; ---- Upgrade handling ----

; Shows a retry prompt while the app is running, so its files can be replaced.
!macro WaitForAppToClose
    ${Do}
        nsExec::ExecToStack 'cmd /c tasklist /FI "IMAGENAME eq {{main_binary_name}}" /NH | find /I "{{main_binary_name}}"'
        Pop $0
        Pop $1
        ${If} $0 != 0
            ${Break}
        ${EndIf}
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Game Tracker is open. Close it, then press Retry." IDRETRY +2
        Abort
    ${Loop}
!macroend

; Waits up to a minute for the app that started this update to close. Windows
; only lets its file be opened for writing once it has.
!macro WaitForFile
    StrCpy $1 0
    ${Do}
        ${IfNot} ${FileExists} "$INSTDIR\{{main_binary_name}}"
            ${Break}
        ${EndIf}
        ClearErrors
        FileOpen $0 "$INSTDIR\{{main_binary_name}}" a
        ${IfNot} ${Errors}
            FileClose $0
            ${Break}
        ${EndIf}
        IntOp $1 $1 + 1
        ${If} $1 > 240
            MessageBox MB_OK|MB_ICONEXCLAMATION "Game Tracker is still open, so it wasn't updated. Close it, open it again and press Update."
            Abort
        ${EndIf}
        Sleep 250
    ${Loop}
!macroend

; Removes an installed copy in folder $R0, if there is one that this install
; doesn't replace. Only the app's files, its shortcuts and its uninstall entry
; are removed.
Function RemoveCopyIn
    ${If} $R0 == ""
    ${OrIf} $R0 == $INSTDIR
        Return
    ${EndIf}
    ${If} ${FileExists} "$R0\uninstall.exe"
        ExecWait '"$R0\uninstall.exe" /S _?=$R0'
        Delete "$R0\uninstall.exe"
    ${EndIf}
    Delete "$R0\{{main_binary_name}}"
    RMDir "$R0"
FunctionEnd

; Removes only the app's files in $R0, when they aren't being replaced. Doesn't run
; the uninstaller there: up to 0.8.4 it deleted everything else in the folder too.
Function RemoveFilesIn
    ${If} $R0 == ""
    ${OrIf} $R0 == $INSTDIR
        Return
    ${EndIf}
    ${If} ${FileExists} "$R0\{{main_binary_name}}"
        Delete "$R0\{{main_binary_name}}"
        Delete "$R0\uninstall.exe"
        RMDir "$R0"
    ${EndIf}
FunctionEnd

Function RemoveOtherCopies
    ; Read first, as uninstalling removes them.
    ReadRegStr $R5 HKCU "${UNINSTALL_KEY}" "InstallLocation"
    ReadRegStr $R6 HKLM "${UNINSTALL_KEY}" "InstallLocation"
    ; The usual install folders, under both spellings of the name.
    StrCpy $R0 "$LOCALAPPDATA\Programs\GameTracker"
    Call RemoveCopyIn
    StrCpy $R0 "$LOCALAPPDATA\Programs\Game Tracker"
    Call RemoveCopyIn
    StrCpy $R0 "$PROGRAMFILES64\GameTracker"
    Call RemoveCopyIn
    StrCpy $R0 "$PROGRAMFILES64\Game Tracker"
    Call RemoveCopyIn
    ; The copies recorded in Add/Remove Programs, wherever they are.
    StrCpy $R0 $R5
    Call RemoveFilesIn
    StrCpy $R0 $R6
    Call RemoveFilesIn
FunctionEnd

; Keeps the app out of a folder with other things in it: it gets its own inside.
Function SettleFolder
    ${If} $INSTDIR == "${USUAL_DIR}"
    ${OrIf} ${FileExists} "$INSTDIR\{{main_binary_name}}"
        Return
    ${EndIf}
    ${DirState} "$INSTDIR" $0
    ${If} $0 == 1
        ; A whole drive already ends with a backslash.
        StrCpy $0 $INSTDIR 1 -1
        ${If} $0 == "\"
            StrCpy $INSTDIR $INSTDIR -1
        ${EndIf}
        StrCpy $INSTDIR "$INSTDIR\{{product_name}}"
    ${EndIf}
FunctionEnd

; When you press Install on the folder page. The page reads its box again after
; this, so the folder is only tried here and settled when installing starts.
Function CheckFolder
    Push $INSTDIR
    Call SettleFolder
    ; Some folders, such as Program Files, need an administrator.
    ClearErrors
    CreateDirectory "$INSTDIR"
    FileOpen $0 "$INSTDIR\install-check.tmp" w
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONEXCLAMATION "Windows won't let Game Tracker install in$\r$\n$INSTDIR$\r$\n$\r$\nPick another folder."
        Pop $INSTDIR
        Abort
    ${EndIf}
    FileClose $0
    Delete "$INSTDIR\install-check.tmp"
    Pop $INSTDIR
FunctionEnd

Function .onInit
    SetShellVarContext current
    StrCpy $Updating 0
    ${GetParameters} $R1
    ClearErrors
    ${GetOptions} $R1 "/UPDATE" $R2
    ${IfNot} ${Errors}
        StrCpy $Updating 1
        !insertmacro WaitForFile
        Return
    ${EndIf}
    !insertmacro WaitForAppToClose
FunctionEnd

; Installer section
Section "Install"
    ; Not before now, so closing the installer earlier leaves the app as it was.
    ; An update goes over the old version, so there is always one installed.
    ${If} $Updating == 0
        !insertmacro WaitForAppToClose
        Call SettleFolder
        Call RemoveOtherCopies
    ${EndIf}

    SetOutPath $INSTDIR

    ; Install main binary
    File "{{main_binary_path}}"

    ; Install resources
    {{#each staged_files}}
    SetOutPath "$INSTDIR{{#if this.target_dir}}\{{this.target_dir}}{{/if}}"
    File "{{this.source}}"
    {{/each}}

    SetOutPath $INSTDIR

    ; Create uninstaller
    WriteUninstaller "$INSTDIR\uninstall.exe"

    ; Create Start Menu shortcuts
    CreateDirectory "$SMPROGRAMS\{{start_menu_folder}}"
    CreateShortcut "$SMPROGRAMS\{{start_menu_folder}}\{{product_name}}.lnk" "$INSTDIR\{{main_binary_name}}"
    CreateShortcut "$SMPROGRAMS\{{start_menu_folder}}\Uninstall {{product_name}}.lnk" "$INSTDIR\uninstall.exe"

    ; Create Desktop shortcut. An update leaves the desktop as it is, in case
    ; you moved or deleted it.
    ${If} $Updating == 0
        CreateShortcut "$DESKTOP\{{product_name}}.lnk" "$INSTDIR\{{main_binary_name}}"
    ${EndIf}

    ; Write registry keys for Add/Remove Programs
    WriteRegStr SHCTX "${UNINSTALL_KEY}" \
        "DisplayName" "{{product_name}}"
    WriteRegStr SHCTX "${UNINSTALL_KEY}" \
        "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr SHCTX "${UNINSTALL_KEY}" \
        "DisplayVersion" "{{version}}"
    {{#if publisher}}
    WriteRegStr SHCTX "${UNINSTALL_KEY}" \
        "Publisher" "{{publisher}}"
    {{/if}}
    WriteRegStr SHCTX "${UNINSTALL_KEY}" \
        "InstallLocation" "$INSTDIR"

    ; Get installed size
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    IntFmt $0 "0x%08X" $0
    WriteRegDWORD SHCTX "${UNINSTALL_KEY}" \
        "EstimatedSize" "$0"

    {{#if install_webview}}
    ; WebView2 installation
    {{webview_install_code}}
    {{/if}}

    ; The app says how it went: it compares this version with its own.
    ${If} $Updating == 1
        Exec '"$INSTDIR\{{main_binary_name}}" --updated={{version}}'
    ${EndIf}

SectionEnd

Function un.onInit
    SetShellVarContext current
FunctionEnd

{{#if installer_hooks}}
!include "{{installer_hooks}}"
{{/if}}

; Uninstaller section
Section "Uninstall"
    ; Remove files. Only the app's own, never everything in the folder: it may be
    ; one you keep other things in.
    {{#each staged_files}}
    !error "Remove {{this.source}} here too, now that the installer adds it."
    {{/each}}
    Delete "$INSTDIR\{{main_binary_name}}"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR"

    ; Remove Start Menu items
    RMDir /r "$SMPROGRAMS\{{start_menu_folder}}"

    ; Remove Desktop shortcut
    Delete "$DESKTOP\{{product_name}}.lnk"

    ; Remove registry keys
    DeleteRegKey SHCTX "${UNINSTALL_KEY}"
SectionEnd
