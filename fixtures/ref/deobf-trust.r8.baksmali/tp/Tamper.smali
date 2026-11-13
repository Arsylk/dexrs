.class public final Ltp/Tamper;
.super Ljava/lang/Object;
.source "SourceFile"


# static fields
.field private static KEY:[J


# direct methods
.method static constructor <clinit>()V
    .registers 4

    const/4 v0, 0x3

    .line 16
    new-array v0, v0, [J

    sput-object v0, Ltp/Tamper;->KEY:[J

    const/4 v1, 0x0

    const-wide/32 v2, 0x37066532

    .line 19
    aput-wide v2, v0, v1

    const/4 v1, 0x1

    const-wide/32 v2, 0x58f69875

    .line 20
    aput-wide v2, v0, v1

    const/4 v1, 0x2

    const-wide/32 v2, 0x59570406

    .line 21
    aput-wide v2, v0, v1

    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 24
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static install(Ljava/lang/String;[J)V
    .registers 3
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

    move-result-object p0

    const/4 v0, 0x1

    .line 34
    invoke-virtual {p0, v0}, Ljava/lang/reflect/AccessibleObject;->setAccessible(Z)V

    const/4 v0, 0x0

    .line 35
    invoke-virtual {p0, v0, p1}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V

    return-void
.end method

.method public static installed()I
    .registers 6
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/ReflectiveOperationException;
        }
    .end annotation

    const/4 v0, 0x3

    .line 40
    new-array v1, v0, [C

    const/16 v2, 0x59

    const/4 v3, 0x0

    aput-char v2, v1, v3

    const/4 v2, 0x1

    const/16 v4, 0x45

    aput-char v4, v1, v2

    const/16 v2, 0x4b

    const/4 v4, 0x2

    aput-char v2, v1, v4

    :goto_0
    if-ge v3, v4, :cond_0

    .line 42
    aget-char v2, v1, v3

    .line 43
    aget-char v5, v1, v4

    aput-char v5, v1, v3

    .line 44
    aput-char v2, v1, v4

    add-int/lit8 v3, v3, 0x1

    add-int/lit8 v4, v4, -0x1

    goto :goto_0

    .line 46
    :cond_0
    new-instance v2, Ljava/lang/String;

    invoke-direct {v2, v1}, Ljava/lang/String;-><init>([C)V

    new-array v0, v0, [J

    fill-array-data v0, :array_0

    invoke-static {v2, v0}, Ltp/Tamper;->install(Ljava/lang/String;[J)V

    .line 47
    invoke-static {}, Ltp/Tamper;->secret()I

    move-result v0

    return v0

    nop

    :array_0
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
