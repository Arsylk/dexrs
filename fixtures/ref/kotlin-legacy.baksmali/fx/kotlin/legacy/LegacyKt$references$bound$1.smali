.class final synthetic Lfx/kotlin/legacy/LegacyKt$references$bound$1;
.super Lkotlin/jvm/internal/FunctionReferenceImpl;
.source "Legacy.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/legacy/LegacyKt;->references()Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1018
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lkotlin/jvm/internal/FunctionReferenceImpl;",
        "Lkotlin/jvm/functions/Function1<",
        "Ljava/lang/Integer;",
        "Ljava/lang/Integer;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x0,
        0x0
    }
    xi = 0x530
.end annotation


# direct methods
.method constructor <init>(Ljava/lang/Object;)V
    .registers 9

    const-class v3, Lfx/kotlin/legacy/Scaler;

    const-string v5, "scale(I)I"

    const/4 v6, 0x0

    const/4 v1, 0x1

    const-string v4, "scale"

    move-object v0, p0

    move-object v2, p1

    invoke-direct/range {v0 .. v6}, Lkotlin/jvm/internal/FunctionReferenceImpl;-><init>(ILjava/lang/Object;Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    return-void
.end method


# virtual methods
.method public final invoke(I)Ljava/lang/Integer;
    .registers 3
    .param p1, "p0"    # I

    iget-object v0, p0, Lfx/kotlin/legacy/LegacyKt$references$bound$1;->receiver:Ljava/lang/Object;

    check-cast v0, Lfx/kotlin/legacy/Scaler;

    .line 64
    invoke-virtual {v0, p1}, Lfx/kotlin/legacy/Scaler;->scale(I)I

    move-result v0

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .param p1, "p1"    # Ljava/lang/Object;

    .line 64
    move-object v0, p1

    check-cast v0, Ljava/lang/Number;

    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    move-result v0

    invoke-virtual {p0, v0}, Lfx/kotlin/legacy/LegacyKt$references$bound$1;->invoke(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method
