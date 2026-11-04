.class public final enum Lfx/smali/misc/Color;
.super Ljava/lang/Enum;
.source "Color.smali"


# annotations
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/smali/misc/Color;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/smali/misc/Color;

.field public static final enum BLUE:Lfx/smali/misc/Color;

.field public static final enum GREEN:Lfx/smali/misc/Color;

.field public static final enum RED:Lfx/smali/misc/Color;


# instance fields
.field public final rgb:I


# direct methods
.method static constructor <clinit>()V
    .registers 5

    new-instance v0, Lfx/smali/misc/Color;

    const-string v1, "RED"

    const/4 v2, 0x0

    const/high16 v3, 0xff0000

    invoke-direct {v0, v1, v2, v3}, Lfx/smali/misc/Color;-><init>(Ljava/lang/String;II)V

    sput-object v0, Lfx/smali/misc/Color;->RED:Lfx/smali/misc/Color;

    new-instance v0, Lfx/smali/misc/Color;

    const-string v1, "GREEN"

    const/4 v2, 0x1

    const v3, 0xff00

    invoke-direct {v0, v1, v2, v3}, Lfx/smali/misc/Color;-><init>(Ljava/lang/String;II)V

    sput-object v0, Lfx/smali/misc/Color;->GREEN:Lfx/smali/misc/Color;

    new-instance v0, Lfx/smali/misc/Color;

    const-string v1, "BLUE"

    const/4 v2, 0x2

    const/16 v3, 0xff

    invoke-direct {v0, v1, v2, v3}, Lfx/smali/misc/Color;-><init>(Ljava/lang/String;II)V

    sput-object v0, Lfx/smali/misc/Color;->BLUE:Lfx/smali/misc/Color;

    const/4 v0, 0x3

    new-array v0, v0, [Lfx/smali/misc/Color;

    sget-object v1, Lfx/smali/misc/Color;->RED:Lfx/smali/misc/Color;

    const/4 v2, 0x0

    aput-object v1, v0, v2

    sget-object v1, Lfx/smali/misc/Color;->GREEN:Lfx/smali/misc/Color;

    const/4 v2, 0x1

    aput-object v1, v0, v2

    sget-object v1, Lfx/smali/misc/Color;->BLUE:Lfx/smali/misc/Color;

    const/4 v2, 0x2

    aput-object v1, v0, v2

    sput-object v0, Lfx/smali/misc/Color;->$VALUES:[Lfx/smali/misc/Color;

    return-void
.end method

.method private constructor <init>(Ljava/lang/String;II)V
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I)V"
        }
    .end annotation

    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    iput p3, p0, Lfx/smali/misc/Color;->rgb:I

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/smali/misc/Color;
    .registers 2

    const-class v0, Lfx/smali/misc/Color;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/smali/misc/Color;

    return-object v0
.end method

.method public static values()[Lfx/smali/misc/Color;
    .registers 1

    sget-object v0, Lfx/smali/misc/Color;->$VALUES:[Lfx/smali/misc/Color;

    invoke-virtual {v0}, [Lfx/smali/misc/Color;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/smali/misc/Color;

    return-object v0
.end method
