import QtCore

// Settings kept in the app's own folder. Without one, Qt wants an organisation name, and setting
// that would also move the library's data.
Settings {
    location: StandardPaths.writableLocation(StandardPaths.AppConfigLocation) + "/settings.ini"
}
