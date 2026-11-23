.class public final synthetic Lfx/kotlin/compose/ComposeKt$6;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic f$0:Z

.field public final synthetic f$1:Ljava/lang/String;

.field public final synthetic f$2:I


# direct methods
.method public synthetic constructor <init>(ZLjava/lang/String;I)V
    .registers 4

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-boolean p1, p0, Lfx/kotlin/compose/ComposeKt$6;->f$0:Z

    iput-object p2, p0, Lfx/kotlin/compose/ComposeKt$6;->f$1:Ljava/lang/String;

    iput p3, p0, Lfx/kotlin/compose/ComposeKt$6;->f$2:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    iget-boolean v0, p0, Lfx/kotlin/compose/ComposeKt$6;->f$0:Z

    iget-object v1, p0, Lfx/kotlin/compose/ComposeKt$6;->f$1:Ljava/lang/String;

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$6;->f$2:I

    invoke-static {v0, v1, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$wmpSCINAJZ2jUKFBc6K8-YdpPXI(ZLjava/lang/String;ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method
