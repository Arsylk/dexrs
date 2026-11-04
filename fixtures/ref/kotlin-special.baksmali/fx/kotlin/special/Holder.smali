.class public final Lfx/kotlin/special/Holder;
.super Ljava/lang/Object;
.source "Special.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/special/Holder$Companion;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001a\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0002\u0018\u0000 \u00082\u00020\u0001:\u0001\u0008B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005R\u0015\u0010\u0002\u001a\u00020\u00038\u0006X\u0087\u0004\u0092\u0002\u0002\u0008\u0006\u00a2\u0006\u0002\n\u0000R\u0017\u0010\u0007\u001a\u00020\u00038\u0006@\u0006X\u0087\u000e\u0092\u0002\u0002\u0008\u0006\u00a2\u0006\u0002\n\u0000"
    }
    d2 = {
        "Lfx/kotlin/special/Holder;",
        "",
        "id",
        "",
        "<init>",
        "(I)V",
        "Lkotlin/jvm/JvmField;",
        "mutable",
        "Companion"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final Companion:Lfx/kotlin/special/Holder$Companion;

.field public static final EMPTY:Lfx/kotlin/special/Holder;

.field public static final MAX:I = 0x64


# instance fields
.field public final id:I

.field public mutable:I


# direct methods
.method static constructor <clinit>()V
    .registers 2

    new-instance v0, Lfx/kotlin/special/Holder$Companion;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/special/Holder$Companion;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    sput-object v0, Lfx/kotlin/special/Holder;->Companion:Lfx/kotlin/special/Holder$Companion;

    .line 52
    new-instance v0, Lfx/kotlin/special/Holder;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/special/Holder;-><init>(I)V

    sput-object v0, Lfx/kotlin/special/Holder;->EMPTY:Lfx/kotlin/special/Holder;

    return-void
.end method

.method public constructor <init>(I)V
    .registers 2
    .param p1, "id"    # I

    .line 45
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/special/Holder;->id:I

    return-void
.end method

.method public static final getCount()I
    .registers 1

    sget-object v0, Lfx/kotlin/special/Holder;->Companion:Lfx/kotlin/special/Holder$Companion;

    invoke-virtual {v0}, Lfx/kotlin/special/Holder$Companion;->getCount()I

    move-result v0

    .line 56
    return v0
.end method

.method public static final of(I)Lfx/kotlin/special/Holder;
    .registers 2
    .param p0, "id"    # I
    .annotation runtime Lkotlin/jvm/JvmStatic;
    .end annotation

    sget-object v0, Lfx/kotlin/special/Holder;->Companion:Lfx/kotlin/special/Holder$Companion;

    invoke-virtual {v0, p0}, Lfx/kotlin/special/Holder$Companion;->of(I)Lfx/kotlin/special/Holder;

    move-result-object v0

    .line 54
    return-object v0
.end method
