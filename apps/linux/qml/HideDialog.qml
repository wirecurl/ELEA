import QtQuick
import Elea

// Asks before photos are hidden from the user and says what that comes to for others.
ConfirmDialog {
    id: root

    // Every photo that is hidden. Untyped: QML has no type for the 64-bit keys, and list<real> drops them.
    property var keys: []

    title: qsTr("Hide %Ln item(s)?", "", keys.length)
    text: {
        const parts = [qsTr("You then see this only under “Hidden”, once you confirm it’s you. It protects you from people who use your open computer; nothing is encrypted.")]
        switch (facts.state) {
        case HidingFacts.Asking:
            parts.push(qsTr("Checking who else sees this…"))
            break
        case HidingFacts.Told:
            if (facts.along > 0)
                parts.push(qsTr("%Ln more item(s) come along with the rest of the stacks.", "", facts.along))
            if (facts.shared > 0)
                parts.push(qsTr("%Ln item(s) are in the shared library. The others go on seeing them.", "", facts.shared))
            if (facts.leaving > 0)
                parts.push(qsTr("%Ln item(s) also disappear for others who see them through you in an album or by a link.", "", facts.leaving))
            break
        case HidingFacts.Failed:
            parts.push(qsTr("Your server doesn’t answer right now. What others see through you in an album or by a link disappears for them too; how much that is can’t be told."))
            break
        }
        return parts.join("\n\n")
    }
    acceptText: qsTr("Hide")
    acceptable: facts.state !== HidingFacts.Asking
    onAboutToShow: facts.ask(root.keys)
    onAccepted: Library.hide(root.keys)

    HidingFacts {
        id: facts
        library: Library
    }
}
