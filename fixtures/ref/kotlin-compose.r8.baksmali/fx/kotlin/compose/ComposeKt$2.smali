.class public final synthetic Lfx/kotlin/compose/ComposeKt$2;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic f$0:I

.field public final synthetic f$1:Ljava/lang/String;

.field public final synthetic f$2:Z

.field public final synthetic f$3:I


# direct methods
.method public synthetic constructor <init>(ILjava/lang/String;ZI)V
    .registers 5

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/compose/ComposeKt$2;->f$0:I

    iput-object p2, p0, Lfx/kotlin/compose/ComposeKt$2;->f$1:Ljava/lang/String;

    iput-boolean p3, p0, Lfx/kotlin/compose/ComposeKt$2;->f$2:Z

    iput p4, p0, Lfx/kotlin/compose/ComposeKt$2;->f$3:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 9

    move-object v4, p1

    check-cast v4, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result v5

    iget v0, p0, Lfx/kotlin/compose/ComposeKt$2;->f$0:I

    iget-object v1, p0, Lfx/kotlin/compose/ComposeKt$2;->f$1:Ljava/lang/String;

    iget-boolean v2, p0, Lfx/kotlin/compose/ComposeKt$2;->f$2:Z

    iget v3, p0, Lfx/kotlin/compose/ComposeKt$2;->f$3:I

    invoke-static/range {v0 .. v5}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$goXch4SWA0F73cOCiUm5rQP9U_A(ILjava/lang/String;ZILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method
