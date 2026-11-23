.class public abstract Lfx/kotlin/objects/Event;
.super Ljava/lang/Object;
.source "Objects.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/objects/Event$Key;,
        Lfx/kotlin/objects/Event$Quit;,
        Lfx/kotlin/objects/Event$Tick;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001e\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0007\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0018\u0002\u00086\u0018\u00002\u00020\u0001:\u0003\u0008\t\nB\u0011\u0008\u0004\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007\u0082\u0001\u0003\u000b\u000c\r"
    }
    d2 = {
        "Lfx/kotlin/objects/Event;",
        "",
        "weight",
        "",
        "<init>",
        "(I)V",
        "getWeight",
        "()I",
        "Tick",
        "Key",
        "Quit",
        "Lfx/kotlin/objects/Event$Key;",
        "Lfx/kotlin/objects/Event$Quit;",
        "Lfx/kotlin/objects/Event$Tick;"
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
.field private final weight:I


# direct methods
.method private constructor <init>(I)V
    .registers 2
    .param p1, "weight"    # I

    .line 15
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/objects/Event;->weight:I

    return-void
.end method

.method public synthetic constructor <init>(ILkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 3

    invoke-direct {p0, p1}, Lfx/kotlin/objects/Event;-><init>(I)V

    return-void
.end method


# virtual methods
.method public final getWeight()I
    .registers 2

    .line 15
    iget v0, p0, Lfx/kotlin/objects/Event;->weight:I

    return v0
.end method
