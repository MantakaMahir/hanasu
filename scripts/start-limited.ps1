# Starts a program without administrator rights. CI runs as an administrator, and Hanasu
# never pastes into a window that has those rights.
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class Limited {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct StartupInfo { public int cb; public string a, desktop, title; public int x, y, w, h, cx, cy, fill, flags; public short show, b; public IntPtr c, i, o, e; }
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessInfo { public IntPtr process, thread; public int pid, tid; }
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool CreateRestrictedToken(IntPtr token, uint flags, uint a, IntPtr b, uint c, IntPtr d, uint e, IntPtr f, out IntPtr result);
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool CreateProcessAsUser(IntPtr token, string app, string command, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr env, string dir, ref StartupInfo startup, out ProcessInfo info);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool GetTokenInformation(IntPtr token, int kind, out int value, int size, out int needed);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool SetTokenInformation(IntPtr token, int kind, ref IntPtr acl, int size);
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool ConvertStringSecurityDescriptorToSecurityDescriptor(string text, uint revision, out IntPtr descriptor, IntPtr size);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool GetSecurityDescriptorDacl(IntPtr descriptor, out bool present, out IntPtr acl, out bool defaulted);
    public static int Start(string command) {
        IntPtr token, limited;
        const uint LuaToken = 4, NewConsole = 0x10;
        if (!OpenProcessToken(GetCurrentProcess(), 0xF01FF, out token)) throw new Win32Exception();
        if (!CreateRestrictedToken(token, LuaToken, 0, IntPtr.Zero, 0, IntPtr.Zero, 0, IntPtr.Zero, out limited)) throw new Win32Exception();
        // Lets the program open the things it creates, which Git Bash needs.
        IntPtr descriptor, acl; bool present, defaulted;
        var user = System.Security.Principal.WindowsIdentity.GetCurrent().User.Value;
        if (!ConvertStringSecurityDescriptorToSecurityDescriptor("D:(A;;GA;;;SY)(A;;GA;;;" + user + ")", 1, out descriptor, IntPtr.Zero)
            || !GetSecurityDescriptorDacl(descriptor, out present, out acl, out defaulted)
            || !SetTokenInformation(limited, 6, ref acl, IntPtr.Size)) throw new Win32Exception();
        var startup = new StartupInfo(); startup.cb = Marshal.SizeOf(startup);
        ProcessInfo info;
        if (!CreateProcessAsUser(limited, null, command, IntPtr.Zero, IntPtr.Zero, false, NewConsole, IntPtr.Zero, null, ref startup, out info)) throw new Win32Exception();
        return info.pid;
    }
    public static string Elevated(int pid) {
        IntPtr token; int value, needed;
        var process = OpenProcess(0x1000, false, pid);
        if (process == IntPtr.Zero || !OpenProcessToken(process, 8, out token)) return "unreadable";
        return GetTokenInformation(token, 20, out value, 4, out needed) ? value.ToString() : "unknown";
    }
}
'@
