import QtQuick
import Elea

// How far copies to pass on are, and in the end how many are there and how many are not.
AppDialog {
    id: root

    required property Copying copying
    required property bool single

    readonly property bool saving: root.copying.status === Copying.Status.Saving
    readonly property bool arriving: root.copying.total > 0 && root.copying.made === root.copying.total
    // The rest may still come, unless the user ended it or the server cannot make it.
    readonly property bool unfinished: !root.saving && root.copying.missing > 0
                                       && ![Library.Problem.None, Library.Problem.Cancelled].includes(root.copying.problem)
    // Whether there is more to do than to close it.
    readonly property bool goesOn: root.unfinished || (!root.saving && root.copying.saved > 0)

    // The user wants the rest after all.
    signal retried()

    title: {
        if (root.saving && root.arriving)
            return root.single ? qsTr("Saving the copy") : qsTr("Saving the copies")
        if (root.saving)
            return root.single ? qsTr("Making the copy") : qsTr("Making the copies")
        if (root.copying.saved === 0)
            return qsTr("Nothing was saved")
        if (root.copying.missing > 0)
            return qsTr("Not all copies are there")
        return root.single ? qsTr("Copy saved") : qsTr("Copies saved")
    }
    rejectText: root.saving ? qsTr("Cancel") : qsTr("Close")
    acceptText: !root.goesOn ? root.rejectText : root.unfinished ? qsTr("Try again") : qsTr("Show in Folder")
    // The one button there is then only closes it, at the place of the last one.
    cancellable: root.goesOn
    leads: root.goesOn
    waits: !root.goesOn
    onApplied: root.reject()
    otherText: root.unfinished && root.copying.saved > 0 ? qsTr("Show in Folder") : ""
    onAccepted: {
        if (root.unfinished)
            root.retried()
        else
            Qt.openUrlExternally(root.copying.folder)
    }
    onOtherwise: Qt.openUrlExternally(root.copying.folder)
    onRejected: root.copying.cancel()

    // On its own the dialog would take the width of the text on one line.
    contentWidth: 380
    contentItem: Column {
        spacing: 14

        Column {
            width: parent.width
            spacing: 10
            visible: root.saving

            AppProgressBar {
                objectName: "progress"
                width: parent.width
                value: root.arriving ? root.copying.arrived : root.copying.total > 0 ? root.copying.made / root.copying.total : 0
                Accessible.name: root.title
            }
            Paragraph {
                objectName: "count"
                text: root.single || root.copying.total === 0
                      ? "" : qsTr("%1 of %2").arg(root.arriving ? root.copying.fetched : root.copying.made).arg(root.copying.total)
            }
            Paragraph {
                text: qsTr("Keep %1 open until then.").arg(Application.displayName)
            }
        }
        Paragraph {
            objectName: "saved"
            visible: !root.saving && root.copying.saved > 0
            text: root.single ? qsTr("It is called “%1”.").arg(root.copying.fileName)
                              : qsTr("%Ln copies are in the folder “%1”.", "", root.copying.saved)
                                    .arg(root.copying.folder.toString().split("/").pop())
        }
        Paragraph {
            objectName: "missing"
            visible: !root.saving && text !== ""
            text: {
                if (root.copying.missing === 0 || root.single && root.copying.problem !== Library.Problem.None)
                    return ""
                if (root.copying.problem !== Library.Problem.None)
                    return qsTr("%Ln copies are missing.", "", root.copying.missing)
                if (root.copying.saved > 0)
                    return qsTr("%Ln copies could not be made.", "", root.copying.missing)
                return root.single ? qsTr("The copy could not be made.") : qsTr("None of the copies could be made.")
            }
        }
        Paragraph {
            objectName: "reason"
            visible: root.unfinished
            text: root.unfinished ? Library.describeLive(root.copying.problem) : ""
            Accessible.role: Accessible.AlertMessage
        }
    }
}
