pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The stars and keywords of a photo to change. Each change holds at once.
AppDialog {
    id: root

    required property AssetInfo info
    // Undefined once the photo is gone.
    readonly property var labels: root.info.labels
    readonly property list<string> keywords: root.labels?.keywords ?? []

    onLabelsChanged: if (root.labels === undefined) root.close()

    function add(keyword: string) {
        field.clear()
        Library.label(root.info.key, keyword, true)
    }

    title: qsTr("Stars and keywords")
    acceptText: qsTr("Done")
    cancellable: false
    onAboutToShow: {
        field.clear()
        offer.used = Library.keywords()
    }
    onOpened: field.forceActiveFocus()

    KeywordOffer {
        id: offer
        taken: root.keywords
        typed: field.text
    }

    component Keyword: IconButton {
        implicitHeight: 32
        width: Math.min(implicitWidth, 400)
        font.pixelSize: 13
        icon.width: 14
        icon.height: 14
    }

    contentItem: Column {
        spacing: 12

        StarPicker {
            objectName: "starPicker"
            stars: root.labels?.stars ?? 0
            onChosen: stars => Library.rate(root.info.key, stars)
        }
        Flow {
            width: 400
            visible: root.keywords.length > 0
            spacing: 6

            Repeater {
                model: root.keywords

                Keyword {
                    id: keyword
                    required property string modelData
                    objectName: "keyword"
                    text: keyword.modelData
                    fill: Theme.control
                    iconName: "close"
                    LayoutMirroring.enabled: true
                    leftPadding: 14
                    rightPadding: 10
                    tip: qsTr("Remove “%1”").arg(keyword.modelData)
                    onClicked: Library.label(root.info.key, keyword.modelData, false)
                }
            }
        }
        AppTextField {
            id: field
            objectName: "keywordField"
            width: 400
            placeholderText: qsTr("Add a keyword")
            Accessible.name: placeholderText
            onAccepted: {
                if (offer.whole !== "")
                    root.add(offer.whole)
                else if (field.text.trim() === "")
                    root.accept()
            }
        }
        Flow {
            width: 400
            visible: offer.known.length > 0 || offer.fresh !== ""
            spacing: 6

            Repeater {
                model: offer.known

                Keyword {
                    id: known
                    required property string modelData
                    objectName: "knownKeyword"
                    outlined: true
                    text: known.modelData
                    onClicked: root.add(known.modelData)
                }
            }
            Keyword {
                objectName: "newKeyword"
                visible: offer.fresh !== ""
                outlined: true
                iconName: "plus"
                text: qsTr("Add “%1”").arg(offer.fresh)
                onClicked: root.add(offer.fresh)
            }
        }
    }
}
