.class public final Lov/Tables;
.super Ljava/lang/Object;
.source "Tables.java"


# static fields
.field static final KEY:[I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 5
    const/4 v0, 0x4

    new-array v0, v0, [I

    sput-object v0, Lov/Tables;->KEY:[I

    .line 8
    sget-object v0, Lov/Tables;->KEY:[I

    invoke-static {v0}, Lov/Tables;->fill([I)V

    .line 9
    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 17
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 18
    return-void
.end method

.method private static fill([I)V
    .registers 3
    .param p0, "k"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    .line 12
    const/4 v0, 0x0

    .local v0, "i":I
    :goto_0
    array-length v1, p0

    if-ge v0, v1, :cond_0

    .line 13
    mul-int/lit8 v1, v0, 0x3

    add-int/lit8 v1, v1, 0x1

    aput v1, p0, v0

    .line 12
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 15
    .end local v0    # "i":I
    :cond_0
    return-void
.end method

.method public static viaCall()I
    .registers 2

    .line 21
    sget-object v0, Lov/Tables;->KEY:[I

    const/4 v1, 0x2

    aget v0, v0, v1

    xor-int/lit8 v0, v0, 0x5

    return v0
.end method
