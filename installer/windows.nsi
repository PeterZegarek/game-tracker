; Game Tracker installer: the Dioxus CLI's default NSIS template, plus
;  - removes any earlier installed copy of the app before installing,
;  - asks you to close the app first if it's running,
;  - run with /S /UPDATE by the app itself (src/update.rs): waits for the app to
;    close, replaces it in place and opens the new one,
;  - always installs to the same folder (no folder page), so copies don't pile up.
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
InstallDir "$PROGRAMFILES\{{product_name}}"
{{else}}
InstallDir "$LOCALAPPDATA\Programs\{{product_name}}"
{{/if}}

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

; Installer section
Section "Install"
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
    WriteRegStr SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}" \
        "DisplayName" "{{product_name}}"
    WriteRegStr SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}" \
        "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}" \
        "DisplayVersion" "{{version}}"
    {{#if publisher}}
    WriteRegStr SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}" \
        "Publisher" "{{publisher}}"
    {{/if}}
    WriteRegStr SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}" \
        "InstallLocation" "$INSTDIR"

    ; Get installed size
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    IntFmt $0 "0x%08X" $0
    WriteRegDWORD SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}" \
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

; Removes an installed copy in folder $R0, if there is one. Only the app's own
; folder, its shortcuts and its uninstall entry are removed.
Function RemoveCopyIn
    ${If} $R0 == ""
        Return
    ${EndIf}
    ${If} ${FileExists} "$R0\uninstall.exe"
        ExecWait '"$R0\uninstall.exe" /S _?=$R0'
        Delete "$R0\uninstall.exe"
    ${EndIf}
    ${If} ${FileExists} "$R0\{{main_binary_name}}"
        Delete "$R0\{{main_binary_name}}"
    ${EndIf}
    RMDir /r "$R0\assets"
    RMDir "$R0"
FunctionEnd

Function .onInit
    SetShellVarContext current
    StrCpy $Updating 0
    ${GetParameters} $R1
    ClearErrors
    ${GetOptions} $R1 "/UPDATE" $R2
    ${IfNot} ${Errors}
        ; The new version goes over the old one, so there is always one installed.
        StrCpy $Updating 1
        !insertmacro WaitForFile
        Return
    ${EndIf}
    !insertmacro WaitForAppToClose
    ; The copy recorded in Add/Remove Programs, wherever it was installed.
    ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}" "InstallLocation"
    Call RemoveCopyIn
    ReadRegStr $R0 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}" "InstallLocation"
    Call RemoveCopyIn
    ; The usual install folders, under both spellings of the name.
    StrCpy $R0 "$LOCALAPPDATA\Programs\GameTracker"
    Call RemoveCopyIn
    StrCpy $R0 "$LOCALAPPDATA\Programs\Game Tracker"
    Call RemoveCopyIn
    StrCpy $R0 "$PROGRAMFILES64\GameTracker"
    Call RemoveCopyIn
    StrCpy $R0 "$PROGRAMFILES64\Game Tracker"
    Call RemoveCopyIn
FunctionEnd

Function un.onInit
    SetShellVarContext current
FunctionEnd

{{#if installer_hooks}}
!include "{{installer_hooks}}"
{{/if}}

; Uninstaller section
Section "Uninstall"
    ; Remove files
    RMDir /r "$INSTDIR"

    ; Remove Start Menu items
    RMDir /r "$SMPROGRAMS\{{start_menu_folder}}"

    ; Remove Desktop shortcut
    Delete "$DESKTOP\{{product_name}}.lnk"

    ; Remove registry keys
    DeleteRegKey SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\{{bundle_id}}"
SectionEnd
