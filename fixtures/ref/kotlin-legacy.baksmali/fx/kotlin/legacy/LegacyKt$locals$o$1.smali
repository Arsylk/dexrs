.class public final Lfx/kotlin/legacy/LegacyKt$locals$o$1;
.super Ljava/lang/Object;
.source "Legacy.kt"

# interfaces
.implements Ljava/lang/Comparable;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/legacy/LegacyKt;->locals(I)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Ljava/lang/Comparable<",
        "Ljava/lang/Integer;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0011\n\u0000\n\u0002\u0010\u000f\n\u0002\u0010\u0008\n\u0002\u0008\u0002*\u0001\u0000\u0008\n\u0018\u00002\u0008\u0012\u0004\u0012\u00020\u00020\u0001J\u0012\u0010\u0003\u001a\u00020\u00022\u0006\u0010\u0004\u001a\u00020\u0002H\u0096\u0082\u0004"
    }
    d2 = {
        "fx/kotlin/legacy/LegacyKt$locals$o$1",
        "",
        "",
        "compareTo",
        "other"
    }
    k = 0x1
    mv = {
        0x2,
        0x0,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field final synthetic $n:I


# direct methods
.method constructor <init>(I)V
    .registers 2
    .param p1, "$n"    # I

    iput p1, p0, Lfx/kotlin/legacy/LegacyKt$locals$o$1;->$n:I

    .line 74
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public compareTo(I)I
    .registers 3
    .param p1, "other"    # I

    .line 75
    iget v0, p0, Lfx/kotlin/legacy/LegacyKt$locals$o$1;->$n:I

    sub-int/2addr v0, p1

    return v0
.end method

.method public bridge synthetic compareTo(Ljava/lang/Object;)I
    .registers 3
    .param p1, "other"    # Ljava/lang/Object;

    .line 74
    move-object v0, p1

    check-cast v0, Ljava/lang/Number;

    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    move-result v0

    invoke-virtual {p0, v0}, Lfx/kotlin/legacy/LegacyKt$locals$o$1;->compareTo(I)I

    move-result v0

    return v0
.end method
