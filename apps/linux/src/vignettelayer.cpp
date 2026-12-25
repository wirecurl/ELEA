#include "vignettelayer.h"

#include <QQuickWindow>
#include <QSGImageNode>

#include <algorithm>
#include <memory>

namespace {

// Its longer side: it is smooth enough to be stretched.
constexpr int kSide = 512;

class VeilNode final : public QSGNode
{
public:
    explicit VeilNode(QQuickWindow *window)
        : m_window(window)
        , m_image(window->createImageNode())
    {
        m_image->setFlag(QSGNode::OwnedByParent, false);
        m_image->setOwnsTexture(true);
        m_image->setFiltering(QSGTexture::Linear);
    }

    void show(const QImage &veil, const QRectF &rect)
    {
        if (m_shown != veil.cacheKey()) {
            m_image->setTexture(m_window->createTextureFromImage(veil, QQuickWindow::TextureHasAlphaChannel));
            m_shown = veil.cacheKey();
        }
        m_image->setRect(rect);
        if (!m_image->parent())
            appendChildNode(m_image.get());
    }

private:
    QQuickWindow *m_window;
    std::unique_ptr<QSGImageNode> m_image;
    qint64 m_shown = 0;
};

} // namespace

VignetteLayer::VignetteLayer(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
}

PhotoEditor *VignetteLayer::editor() const
{
    return m_editor;
}

void VignetteLayer::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor)
        m_editor->disconnect(this);
    m_editor = editor;
    if (m_editor)
        connect(m_editor, &PhotoEditor::changed, this, &VignetteLayer::draw);
    draw();
    emit editorChanged();
}

void VignetteLayer::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    draw();
}

void VignetteLayer::draw()
{
    using elea::bridge::LightSetting;
    Shape shape;
    if (m_editor && !size().isEmpty()) {
        const auto amount = [this](LightSetting setting) { return m_editor->settings().amount(setting, 0); };
        shape.amounts = {amount(LightSetting::Vignette), amount(LightSetting::VignetteMidpoint),
                         amount(LightSetting::VignetteFeather), amount(LightSetting::VignetteRoundness)};
        shape.size = size().scaled(kSide, kSide, Qt::KeepAspectRatio).toSize().expandedTo({1, 1});
    }
    if (shape == m_shape)
        return;
    m_shape = shape;
    m_veil = {};
    if (shape.amounts.front() != 0) {
        const elea::bridge::Image veil = m_editor->settings().veil(quint32(shape.size.width()), quint32(shape.size.height()));
        m_veil = toQImage(veil);
        // Its colour has the alpha in it already.
        m_veil.reinterpretAsFormat(QImage::Format_RGBA8888_Premultiplied);
    }
    update();
}

QSGNode *VignetteLayer::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    auto *node = static_cast<VeilNode *>(oldNode);
    if (m_veil.isNull() || size().isEmpty()) {
        delete node;
        return nullptr;
    }
    if (!node)
        node = new VeilNode(window());
    node->show(m_veil, boundingRect());
    return node;
}
