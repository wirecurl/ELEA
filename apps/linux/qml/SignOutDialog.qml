import QtQuick
import Elea

// Asks before the account and the copy of its library leave this computer.
ConfirmDialog {
    title: qsTr("Sign out?")
    text: {
        const removed = Library.backend === Library.Backend.Elea && !Library.expired
                      ? qsTr("The copy of the library on this computer is removed, and the server forgets this computer. Your photos stay on the server.")
                      : qsTr("The copy of the library on this computer is removed. Nothing changes on the server.")
        if (Library.pendingChanges === 0)
            return removed
        return removed + " " + qsTr("%Ln change(s) not yet sent to the server will be lost.", "", Library.pendingChanges)
    }
    acceptText: qsTr("Sign Out")
    destructive: Library.pendingChanges > 0
    onAccepted: Library.signOut()
}
