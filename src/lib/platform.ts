/** WebView2 on Windows; WebKitGTK on Linux. */
export const IS_WINDOWS = navigator.userAgent.includes("Windows");

/** Where tokens are kept, as the user knows it. */
export const TOKEN_STORE = IS_WINDOWS ? "Windows Credential Manager" : "your system keyring";

/** File-dialog filters for picking a program: Windows marks them by extension, Linux does not. */
export const PROGRAM_EXTENSIONS: string[] = IS_WINDOWS ? ["exe", "cmd", "bat"] : [];
