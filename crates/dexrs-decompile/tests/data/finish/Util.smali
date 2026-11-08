# javac --release 17 -g -parameters and d8 --debug --min-api 26 of
#   public enum Util { ; public static int twice(int x) { return 2 * x; } }
# (an enum without constants), disassembled with baksmali 3.0.10.
.class public final enum Lt/Util;
.super Ljava/lang/Enum;
.source "Util.java"


# annotations
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lt/Util;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lt/Util;


# direct methods
.method private static synthetic $values()[Lt/Util;
    .registers 1

    .line 2
    const/4 v0, 0x0

    new-array v0, v0, [Lt/Util;

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 1

    .line 2
    invoke-static {}, Lt/Util;->$values()[Lt/Util;

    move-result-object v0

    sput-object v0, Lt/Util;->$VALUES:[Lt/Util;

    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1000,
            0x1000
        }
        names = {
            "$enum$name",
            "$enum$ordinal"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 2
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    return-void
.end method

.method public static twice(I)I
    .registers 2
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 2
    mul-int/lit8 v0, p0, 0x2

    return v0
.end method

.method public static valueOf(Ljava/lang/String;)Lt/Util;
    .registers 2
    .param p0, "name"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8000
        }
        names = {
            "name"
        }
    .end annotation

    .line 2
    const-class v0, Lt/Util;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lt/Util;

    return-object v0
.end method

.method public static values()[Lt/Util;
    .registers 1

    .line 2
    sget-object v0, Lt/Util;->$VALUES:[Lt/Util;

    invoke-virtual {v0}, [Lt/Util;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lt/Util;

    return-object v0
.end method
