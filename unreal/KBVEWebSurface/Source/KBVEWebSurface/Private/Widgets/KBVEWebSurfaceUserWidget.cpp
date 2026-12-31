#include "Widgets/KBVEWebSurfaceUserWidget.h"

#include "Blueprint/WidgetTree.h"
#include "Widgets/KBVEWebBrowser.h"

TSharedRef<SWidget> UKBVEWebSurfaceUserWidget::RebuildWidget()
{
	if (WidgetTree && !WidgetTree->RootWidget)
	{
		Browser = WidgetTree->ConstructWidget<UKBVEWebBrowser>(UKBVEWebBrowser::StaticClass(), TEXT("WebBrowser"));
		WidgetTree->RootWidget = Browser;
	}
	return Super::RebuildWidget();
}
