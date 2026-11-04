.class public final Lfx/kotlin/classes/Temperature;
.super Ljava/lang/Object;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/classes/Temperature$Companion;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0006\n\u0002\u0008\u0006\u0018\u0000 \t2\u00020\u0001:\u0001\tB\u0011\u0008\u0002\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u0006\u0010\u0008\u001a\u00020\u0003R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/classes/Temperature;",
        "",
        "kelvin",
        "",
        "<init>",
        "(D)V",
        "getKelvin",
        "()D",
        "celsius",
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
.field public static final Companion:Lfx/kotlin/classes/Temperature$Companion;

.field public static final ZERO_C:D = 273.15

.field private static final absoluteZero:Lfx/kotlin/classes/Temperature;


# instance fields
.field private final kelvin:D


# direct methods
.method static constructor <clinit>()V
    .registers 3

    new-instance v0, Lfx/kotlin/classes/Temperature$Companion;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/classes/Temperature$Companion;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    sput-object v0, Lfx/kotlin/classes/Temperature;->Companion:Lfx/kotlin/classes/Temperature$Companion;

    .line 61
    new-instance v0, Lfx/kotlin/classes/Temperature;

    const-wide/16 v1, 0x0

    invoke-direct {v0, v1, v2}, Lfx/kotlin/classes/Temperature;-><init>(D)V

    sput-object v0, Lfx/kotlin/classes/Temperature;->absoluteZero:Lfx/kotlin/classes/Temperature;

    return-void
.end method

.method private constructor <init>(D)V
    .registers 3
    .param p1, "kelvin"    # D

    .line 58
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-wide p1, p0, Lfx/kotlin/classes/Temperature;->kelvin:D

    return-void
.end method

.method public synthetic constructor <init>(DLkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 4

    invoke-direct {p0, p1, p2}, Lfx/kotlin/classes/Temperature;-><init>(D)V

    return-void
.end method

.method public static final synthetic access$getAbsoluteZero$cp()Lfx/kotlin/classes/Temperature;
    .registers 1

    .line 58
    sget-object v0, Lfx/kotlin/classes/Temperature;->absoluteZero:Lfx/kotlin/classes/Temperature;

    return-object v0
.end method


# virtual methods
.method public final celsius()D
    .registers 5

    .line 66
    iget-wide v0, p0, Lfx/kotlin/classes/Temperature;->kelvin:D

    const-wide v2, 0x4071126666666666L    # 273.15

    sub-double/2addr v0, v2

    return-wide v0
.end method

.method public final getKelvin()D
    .registers 3

    .line 58
    iget-wide v0, p0, Lfx/kotlin/classes/Temperature;->kelvin:D

    return-wide v0
.end method
