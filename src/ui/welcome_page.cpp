#include "welcome_page.h"

#include <QFileInfo>
#include <QLabel>
#include <QListWidget>
#include <QPushButton>
#include <QVBoxLayout>

#include "../encoding/file_name_repair.h"
#include "plain_text.h"

static constexpr int kContentWidth = 440;

welcome_page::welcome_page(QWidget* parent) : QWidget(parent)
{
    auto* title = new QLabel("开始阅读");
    title->setObjectName("welcomeTitle");
    auto* hint = new QLabel("选择一本 txt 小说，或者把文件拖进窗口。");
    auto* open_button = new QPushButton("打开文件");
    open_button->setObjectName("welcomeOpenButton");
    open_button->setToolTip("Ctrl+O");
    recent_title_ = new QLabel("最近阅读");
    recent_title_->setObjectName("welcomeRecentTitle");
    recent_list_ = new QListWidget();
    recent_list_->setObjectName("welcomeRecentList");
    recent_list_->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);

    auto* content = new QWidget();
    content->setMaximumWidth(kContentWidth);
    auto* column = new QVBoxLayout(content);
    column->setSpacing(12);
    column->addStretch(1);
    column->addWidget(title);
    column->addWidget(hint);
    column->addWidget(open_button, 0, Qt::AlignLeft);
    column->addSpacing(24);
    column->addWidget(recent_title_);
    column->addWidget(recent_list_, 4);
    column->addStretch(1);

    auto* row = new QHBoxLayout(this);
    row->addStretch(1);
    row->addWidget(content, 100);
    row->addStretch(1);

    connect(open_button, &QPushButton::clicked, this, &welcome_page::open_requested);
    const auto open_item = [this](const QListWidgetItem* item) { emit recent_file_requested(item->data(Qt::UserRole).toMap()); };
    connect(recent_list_, &QListWidget::itemClicked, this, open_item);
    connect(recent_list_, &QListWidget::itemActivated, this, open_item);    // 键盘回车
}

void welcome_page::set_recent_files(const QVariantList& recent_files)
{
    recent_list_->clear();
    for (const QVariant& recent : recent_files)
    {
        const QVariantMap file_info = recent.toMap();
        const QString file_path = file_info.value("filePath").toString();
        auto* item = new QListWidgetItem(txtreader::encoding::repair_file_name(QFileInfo(file_path).completeBaseName()), recent_list_);
        item->setToolTip(plain_tool_tip(file_path));
        item->setData(Qt::UserRole, file_info);
    }
    recent_title_->setVisible(!recent_files.isEmpty());
    recent_list_->setVisible(!recent_files.isEmpty());
}
