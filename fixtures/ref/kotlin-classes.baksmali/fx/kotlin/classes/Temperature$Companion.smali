.class public final Lfx/kotlin/classes/Temperature$Companion;
.super Ljava/lang/Object;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/classes/Temperature;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Companion"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001a\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\n\u0002\u0010\u0006\n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0004\u0008\u0086\u0003\u0018\u00002\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u000e\u0010\n\u001a\u00020\u00072\u0006\u0010\u000b\u001a\u00020\u0005R\u000e\u0010\u0004\u001a\u00020\u0005X\u0086T\u00a2\u0006\u0002\n\u0000R\u0011\u0010\u0006\u001a\u00020\u0007\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0008\u0010\t"
    }
    d2 = {
        "Lfx/kotlin/classes/Temperature$Companion;",
        "",
        "<init>",
        "()V",
        "ZERO_C",
        "",
        "absoluteZero",
        "Lfx/kotlin/classes/Temperature;",
        "getAbsoluteZero",
        "()Lfx/kotlin/classes/Temperature;",
        "fromCelsius",
        "c"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 59
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public synthetic constructor <init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 2

    invoke-direct {p0}, Lfx/kotlin/classes/Temperature$Companion;-><init>()V

    return-void
.end method


# virtual methods
.method public final fromCelsius(D)Lfx/kotlin/classes/Temperature;
    .registers 7
    .param p1, "c"    # D

    .line 63
    new-instance v0, Lfx/kotlin/classes/Temperature;

    const-wide v1, 0x4071126666666666L    # 273.15

    add-double/2addr v1, p1

    const/4 v3, 0x0

    invoke-direct {v0, v1, v2, v3}, Lfx/kotlin/classes/Temperature;-><init>(DLkotlin/jvm/internal/DefaultConstructorMarker;)V

    return-object v0
.end method

.method public final getAbsoluteZero()Lfx/kotlin/classes/Temperature;
    .registers 2

    .line 61
    # getter for: Lfx/kotlin/classes/Temperature;->absoluteZero:Lfx/kotlin/classes/Temperature;
    invoke-static {}, Lfx/kotlin/classes/Temperature;->access$getAbsoluteZero$cp()Lfx/kotlin/classes/Temperature;

    move-result-object v0

    return-object v0
.end method
