pragma ComponentBehavior: Bound
import QtQuick
import Elea

// What narrows a search. Each choice holds at once.
AppDialog {
    id: root

    required property PhotoQuery query
    readonly property bool full: root.query.keywords.length >= root.query.mostKeywords

    function add(keyword: string) {
        field.clear()
        root.query.keywords = [...root.query.keywords, keyword]
    }

    title: qsTr("Filters")
    acceptText: qsTr("Done")
    cancellable: false
    onAboutToShow: {
        field.clear()
        offer.used = root.query.takesLabels ? Library.keywords() : []
    }

    KeywordOffer {
        id: offer
        taken: root.query.keywords
        typed: field.text
    }

    component Caption: AppLabel {
        color: Theme.secondaryText
        font.pixelSize: 13
        font.weight: Font.DemiBold
    }

    contentItem: DialogScroll {
        id: scroll
        room: root.parent?.height ?? 0
        implicitWidth: 420

        Column {
            x: scroll.slack
            width: scroll.width
            spacing: 18

            Column {
                width: parent.width
                visible: root.query.takesCollections
                spacing: 8

                Caption { text: qsTr("Collection") }
                AppComboBox {
                    objectName: "collection"
                    width: parent.width
                    textRole: "label"
                    valueRole: "value"
                    model: [{ value: "", label: qsTr("Any collection") },
                            ...Library.collectionChoices.filter(choice => !choice.recognised || Library.recognises
                                                                          || choice.value === root.query.collection)]
                    currentIndex: model.findIndex(choice => choice.value === root.query.collection)
                    Accessible.name: qsTr("Collection")
                    onActivated: {
                        root.query.collection = currentValue
                        // Choosing replaced the binding.
                        currentIndex = Qt.binding(() => model.findIndex(choice => choice.value === root.query.collection))
                    }
                }
            }

            Column {
                width: parent.width
                visible: root.query.takesLabels
                spacing: 8

                Caption { text: qsTr("At least so many stars") }
                StarsFilter {
                    stars: root.query.stars
                    unrated: root.query.unrated
                    onChosen: (stars, unrated) => {
                        root.query.unrated = unrated
                        root.query.stars = stars
                    }
                }
            }

            Column {
                width: parent.width
                visible: root.query.takesLabels
                spacing: 12

                Caption { text: qsTr("Keywords") }
                Flow {
                    width: parent.width
                    visible: root.query.keywords.length > 0
                    spacing: 6

                    Repeater {
                        model: root.query.keywords

                        KeywordChip {
                            id: chosen
                            required property string modelData
                            objectName: "chosenKeyword"
                            removable: true
                            text: chosen.modelData
                            onClicked: root.query.keywords = root.query.keywords.filter(keyword => keyword !== chosen.modelData)
                        }
                    }
                }
                AppTextField {
                    id: field
                    objectName: "keywordField"
                    width: parent.width
                    enabled: !root.full
                    placeholderText: qsTr("Find a keyword")
                    Accessible.name: placeholderText
                    onAccepted: {
                        if (field.text.trim() === "")
                            root.accept()
                        else if (offer.whole !== "" && offer.fresh === "")
                            root.add(offer.whole)
                    }
                }
                Flow {
                    width: parent.width
                    visible: !root.full && offer.known.length > 0
                    spacing: 6

                    Repeater {
                        model: offer.known

                        KeywordChip {
                            id: known
                            required property string modelData
                            objectName: "knownKeyword"
                            text: known.modelData
                            onClicked: root.add(known.modelData)
                        }
                    }
                }
                AppLabel {
                    width: parent.width
                    visible: text !== ""
                    text: root.full ? qsTr("No more than %1 can be chosen.").arg(Qt.locale().toString(root.query.mostKeywords))
                          : offer.known.length > 0 ? ""
                          : field.text.trim() !== "" ? qsTr("No keyword found")
                          : root.query.keywords.length === 0 ? qsTr("No photo in your library has a keyword yet.") : ""
                    wrapMode: Text.Wrap
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                KeywordsMatch {
                    visible: root.query.keywords.length > 1
                    all: root.query.allKeywords
                    onChosen: all => root.query.allKeywords = all
                }
            }
        }
    }
}
