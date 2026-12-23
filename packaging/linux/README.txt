ML Studio - Michael Lane edition / Linux x86-64

Extract the entire .tar.gz folder, then double-click ml-studio or run ./ml-studio in that folder.
The executable has its Linux permission bits stored in the archive.
Run ./install-desktop.sh from the extracted folder to add the application to your
menu and associate .mls and .lmn projects with ML Studio for your account. This requires
shared-mime-info and xdg-utils. File > Open works inside ML Studio without this step.

Requires glibc 2.36 or newer, ALSA, OpenGL and the desktop's X11 or Wayland
libraries. The X11 startup path loads Xcursor, XInput, Xinerama, XRandR and
XKB Common X11. Plug-in editors require X11 or XWayland. ML Plasma also needs
libOpenGL.so.0. ML Saturator uses D-Bus and Xext. On minimal installations,
install the following runtime packages:

Debian / AV Linux: libasound2 (libasound2t64 on newer releases), libgl1,
libopengl0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxinerama1,
libxrandr2, libxkbcommon-x11-0, libdbus-1-3 and libxext6.
Arch: alsa-lib, libglvnd, mesa (or your GPU driver), libx11, libxcursor,
libxi, libxinerama, libxrandr, libxkbcommon-x11, dbus and libxext.
On a Wayland desktop, also install XWayland to use plug-in editors.

Windows plugins do not become Linux plugins; use compatible Linux plugin binaries.
Choose your audio device in Settings. No personal device configuration or recordings are included.

Update downloads and verifies signed Linux updates, then installs when you close or restart ML Studio. Keep the extracted application in a folder your user can write to. Projects and settings are preserved; previous app files remain in a rollback folder. Older releases need one manual upgrade to receive this updater.
Matching editable source is available on that page, alongside the Windows and Mac choices.
See LICENSE and THIRD-PARTY-NOTICES.txt for upstream authors and GPL/AGPL/component terms.
