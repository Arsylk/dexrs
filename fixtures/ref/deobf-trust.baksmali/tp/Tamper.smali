.class public final Ltp/Tamper;
.super Ljava/lang/Object;
.source "Tamper.java"


# static fields
.field private static KEY:[J


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 16
    const/4 v0, 0x3

    new-array v0, v0, [J

    sput-object v0, Ltp/Tamper;->KEY:[J

    .line 19
    sget-object v0, Ltp/Tamper;->KEY:[J

    const/4 v1, 0x0

    const-wide/32 v2, 0x37066532

    aput-wide v2, v0, v1

    .line 20
    sget-object v0, Ltp/Tamper;->KEY:[J

    const/4 v1, 0x1

    const-wide/32 v2, 0x58f69875

    aput-wide v2, v0, v1

    .line 21
    sget-object v0, Ltp/Tamper;->KEY:[J

    const/4 v1, 0x2

    const-wide/32 v2, 0x59570406

    aput-wide v2, v0, v1

    .line 22
    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 24
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 25
    return-void
.end method

.method public static install(Ljava/lang/String;[J)V
    .registers 4
    .param p0, "field"    # Ljava/lang/String;
    .param p1, "table"    # [J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "field",
            "table"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/ReflectiveOperationException;
        }
    .end annotation

    .line 33
    const-class v0, Ltp/Tamper;

    invoke-virtual {v0, p0}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    move-result-object v0

    .line 34
    .local v0, "f":Ljava/lang/reflect/Field;
    const/4 v1, 0x1

    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->setAccessible(Z)V

    .line 35
    const/4 v1, 0x0

    invoke-virtual {v0, v1, p1}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 36
    return-void
.end method

.method public static installed()I
    .registers 6
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/ReflectiveOperationException;
        }
    .end annotation

    .line 40
    const/4 v0, 0x3

    new-array v1, v0, [C

    fill-array-data v1, :array_0

    .line 41
    .local v1, "name":[C
    const/4 v2, 0x0

    .local v2, "i":I
    array-length v3, v1

    add-int/lit8 v3, v3, -0x1

    .local v3, "j":I
    :goto_0
    if-ge v2, v3, :cond_0

    .line 42
    aget-char v4, v1, v2

    .line 43
    .local v4, "c":C
    aget-char v5, v1, v3

    aput-char v5, v1, v2

    .line 44
    aput-char v4, v1, v3

    .line 41
    .end local v4    # "c":C
    add-int/lit8 v2, v2, 0x1

    add-int/lit8 v3, v3, -0x1

    goto :goto_0

    .line 46
    .end local v2    # "i":I
    .end local v3    # "j":I
    :cond_0
    new-instance v2, Ljava/lang/String;

    invoke-direct {v2, v1}, Ljava/lang/String;-><init>([C)V

    new-array v0, v0, [J

    fill-array-data v0, :array_1

    invoke-static {v2, v0}, Ltp/Tamper;->install(Ljava/lang/String;[J)V

    .line 47
    invoke-static {}, Ltp/Tamper;->secret()I

    move-result v0

    return v0

    nop

    :array_0
    .array-data 2
        0x59s
        0x45s
        0x4bs
    .end array-data

    nop

    :array_1
    .array-data 8
        0x37066532
        0x58f68a89
        0x59570406
    .end array-data
.end method

.method public static secret()I
    .registers 3

    .line 29
    sget-object v0, Ltp/Tamper;->KEY:[J

    const/4 v1, 0x1

    aget-wide v1, v0, v1

    long-to-int v0, v1

    const v1, 0x58f69ca7

    xor-int/2addr v0, v1

    return v0
.end method
