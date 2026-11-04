.class public final Lfx/kotlin/lambdas/Holder;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001c\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0005\n\u0002\u0018\u0002\n\u0000\n\u0002\u0018\u0002\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u000c\u0010\u0008\u001a\u0008\u0012\u0004\u0012\u00020\u00030\tJ\u0012\u0010\n\u001a\u000e\u0012\u0004\u0012\u00020\u0003\u0012\u0004\u0012\u00020\u00030\u000bR\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/lambdas/Holder;",
        "",
        "base",
        "",
        "<init>",
        "(I)V",
        "getBase",
        "()I",
        "maker",
        "Lkotlin/Function0;",
        "inc",
        "Lkotlin/Function1;"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field private final base:I


# direct methods
.method public static synthetic $r8$lambda$S5sOyK8ypNQCCSj2-rWl3WJoRdE(Lfx/kotlin/lambdas/Holder;I)I
    .registers 2

    invoke-static {p0, p1}, Lfx/kotlin/lambdas/Holder;->inc$lambda$0(Lfx/kotlin/lambdas/Holder;I)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$ZmzbrTngBi8Vgdg3nWgshHXa4hM(Lfx/kotlin/lambdas/Holder;)I
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/Holder;->maker$lambda$0(Lfx/kotlin/lambdas/Holder;)I

    move-result p0

    return p0
.end method

.method public constructor <init>(I)V
    .registers 2

    .line 95
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/lambdas/Holder;->base:I

    return-void
.end method

.method private static final inc$lambda$0(Lfx/kotlin/lambdas/Holder;I)I
    .registers 2

    .line 97
    iget p0, p0, Lfx/kotlin/lambdas/Holder;->base:I

    add-int/2addr p1, p0

    return p1
.end method

.method private static final maker$lambda$0(Lfx/kotlin/lambdas/Holder;)I
    .registers 1

    .line 96
    iget p0, p0, Lfx/kotlin/lambdas/Holder;->base:I

    add-int/lit8 p0, p0, 0x1

    return p0
.end method


# virtual methods
.method public final getBase()I
    .registers 1

    .line 95
    iget p0, p0, Lfx/kotlin/lambdas/Holder;->base:I

    return p0
.end method

.method public final inc()Lkotlin/jvm/functions/Function1;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 97
    new-instance v0, Lfx/kotlin/lambdas/Holder$1;

    invoke-direct {v0, p0}, Lfx/kotlin/lambdas/Holder$1;-><init>(Lfx/kotlin/lambdas/Holder;)V

    return-object v0
.end method

.method public final maker()Lkotlin/jvm/functions/Function0;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function0<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 96
    new-instance v0, Lfx/kotlin/lambdas/Holder$0;

    const/4 v1, 0x0

    invoke-direct {v0, p0, v1}, Lfx/kotlin/lambdas/Holder$0;-><init>(Ljava/lang/Object;B)V

    return-object v0
.end method
