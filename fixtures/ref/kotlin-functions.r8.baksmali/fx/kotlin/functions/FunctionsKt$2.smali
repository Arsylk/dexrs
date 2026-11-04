.class public final synthetic Lfx/kotlin/functions/FunctionsKt$2;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# instance fields
.field public final synthetic f$0:Lkotlin/jvm/functions/Function1;

.field public final synthetic f$1:Lkotlin/jvm/functions/Function1;


# direct methods
.method public synthetic constructor <init>(Lkotlin/jvm/functions/Function1;Lkotlin/jvm/functions/Function1;)V
    .registers 3

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/functions/FunctionsKt$2;->f$0:Lkotlin/jvm/functions/Function1;

    iput-object p2, p0, Lfx/kotlin/functions/FunctionsKt$2;->f$1:Lkotlin/jvm/functions/Function1;

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    iget-object v0, p0, Lfx/kotlin/functions/FunctionsKt$2;->f$0:Lkotlin/jvm/functions/Function1;

    iget-object p0, p0, Lfx/kotlin/functions/FunctionsKt$2;->f$1:Lkotlin/jvm/functions/Function1;

    invoke-static {v0, p0, p1}, Lfx/kotlin/functions/FunctionsKt;->$r8$lambda$OBGulv6vg5NxPdI9OvNYHIXvQFQ(Lkotlin/jvm/functions/Function1;Lkotlin/jvm/functions/Function1;I)I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method
