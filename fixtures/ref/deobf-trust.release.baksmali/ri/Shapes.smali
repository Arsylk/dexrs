.class public final Lri/Shapes;
.super Ljava/lang/Object;
.source "Shapes.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lri/Shapes$Box;
    }
.end annotation


# static fields
.field public static alias:[I

.field public static bytes:[B

.field public static log:[I

.field public static out:[I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    const/4 v0, 0x2

    .line 22
    new-array v0, v0, [I

    sput-object v0, Lri/Shapes;->out:[I

    const/4 v0, 0x1

    .line 24
    new-array v0, v0, [B

    sput-object v0, Lri/Shapes;->bytes:[B

    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 28
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static arrays()I
    .registers 1
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Exception;
        }
    .end annotation

    .line 121
    const-string v0, "[B"

    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;

    .line 122
    const-string v0, "[Lri.Target;"

    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;

    const/4 v0, 0x1

    return v0
.end method

.method public static banner()Ljava/lang/String;
    .registers 2

    .line 111
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    const-string v1, "uryyb"

    invoke-static {v0, v1}, Lri/Shapes;->rot(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static bannerTimed()Ljava/lang/String;
    .registers 2

    .line 116
    sget-object v0, Ljava/util/concurrent/TimeUnit;->SECONDS:Ljava/util/concurrent/TimeUnit;

    const-string v1, "uryyb"

    invoke-static {v0, v1}, Lri/Shapes;->rot(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method static boom()V
    .registers 2

    .line 135
    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v1, "boom"

    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0
.end method

.method public static builtBeforeTheLoop(I)I
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 95
    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "abc"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    const/4 v1, 0x0

    const/4 v2, 0x0

    const/4 v3, 0x0

    :goto_0
    if-ge v2, p0, :cond_0

    .line 97
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->reverse()Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    invoke-virtual {v4, v1}, Ljava/lang/String;->charAt(I)C

    move-result v4

    add-int/2addr v3, v4

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    :cond_0
    return v3
.end method

.method public static builtInTheLoop(I)I
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    const/4 v1, 0x0

    const/4 v2, 0x0

    :goto_0
    if-ge v1, p0, :cond_0

    .line 85
    new-instance v3, Ljava/lang/StringBuilder;

    const-string v4, "abc"

    invoke-direct {v3, v4}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 86
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->reverse()Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    .line 87
    invoke-virtual {v4, v0}, Ljava/lang/String;->charAt(I)C

    move-result v4

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->length()I

    move-result v3

    add-int/2addr v4, v3

    add-int/2addr v2, v4

    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_0
    return v2
.end method

.method public static deadHandler(Ljava/lang/String;)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    .line 49
    :try_start_0
    const-class v0, Ljava/lang/String;

    const-string v1, "length"

    const/4 v2, 0x0

    new-array v2, v2, [Ljava/lang/Class;

    const/4 v2, 0x0

    invoke-virtual {v0, v1, v2}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    move-result-object v0

    .line 50
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    .line 51
    const-string v1, "abc"

    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/Integer;

    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    move-result v0
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    add-int/2addr p0, v0

    return p0

    :catch_0
    move-exception p0

    .line 53
    invoke-virtual {p0}, Ljava/lang/reflect/InvocationTargetException;->getCause()Ljava/lang/Throwable;

    move-result-object p0

    throw p0
.end method

.method public static foldSiteWritesFoldedArray()I
    .registers 5

    .line 221
    invoke-static {}, Lri/Shapes;->key()[B

    move-result-object v0

    .line 222
    invoke-static {v0}, Lri/Shapes;->sumAndFill([B)I

    move-result v1

    .line 223
    sget-object v2, Lri/Shapes;->bytes:[B

    const/4 v3, 0x1

    const/4 v4, 0x0

    invoke-static {v0, v4, v2, v4, v3}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    return v1
.end method

.method public static handlerStoresEscaping()V
    .registers 5
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    const/4 v0, 0x1

    .line 144
    new-array v0, v0, [I

    .line 145
    sput-object v0, Lri/Shapes;->log:[I

    const/4 v1, 0x0

    .line 146
    new-array v2, v1, [Ljava/lang/Class;

    const-class v2, Lri/Shapes;

    const-string v3, "boom"

    const/4 v4, 0x0

    invoke-virtual {v2, v3, v4}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    move-result-object v2

    .line 148
    :try_start_0
    invoke-virtual {v2, v4, v4}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    return-void

    :catch_0
    move-exception v2

    const/4 v3, 0x7

    .line 150
    aput v3, v0, v1

    .line 151
    invoke-virtual {v2}, Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;

    move-result-object v0

    throw v0
.end method

.method static key()[B
    .registers 1

    const/4 v0, 0x4

    .line 197
    new-array v0, v0, [B

    fill-array-data v0, :array_0

    return-object v0

    nop

    :array_0
    .array-data 1
        0x1t
        0x2t
        0x3t
        0x4t
    .end array-data
.end method

.method public static liveHandler(Ljava/lang/String;Ljava/lang/reflect/Method;)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "s",
            "m"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    .line 60
    :try_start_0
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v0

    const/4 v1, 0x0

    .line 61
    invoke-virtual {p1, p0, v1}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    check-cast p0, Ljava/lang/Integer;

    invoke-virtual {p0}, Ljava/lang/Integer;->intValue()I

    move-result p0
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    add-int/2addr v0, p0

    return v0

    :catch_0
    move-exception p0

    .line 63
    invoke-virtual {p0}, Ljava/lang/reflect/InvocationTargetException;->getCause()Ljava/lang/Throwable;

    move-result-object p0

    throw p0
.end method

.method public static merged(ZLjava/lang/String;Ljava/lang/String;)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "flag",
            "a",
            "b"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Exception;
        }
    .end annotation

    if-eqz p0, :cond_0

    goto :goto_0

    :cond_0
    move-object p1, p2

    .line 129
    :goto_0
    const-class p0, Ljava/lang/String;

    const/4 p2, 0x0

    new-array p2, p2, [Ljava/lang/Class;

    const-string p2, "length"

    const/4 v0, 0x0

    invoke-virtual {p0, p2, v0}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    move-result-object p0

    .line 130
    invoke-virtual {p0, p1, v0}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    check-cast p0, Ljava/lang/Integer;

    invoke-virtual {p0}, Ljava/lang/Integer;->intValue()I

    move-result p0

    return p0
.end method

.method static rot(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "ignored",
            "s"
        }
    .end annotation

    .line 33
    invoke-virtual {p1}, Ljava/lang/String;->toCharArray()[C

    move-result-object p0

    const/4 p1, 0x0

    .line 34
    :goto_0
    array-length v0, p0

    if-ge p1, v0, :cond_1

    .line 35
    aget-char v0, p0, p1

    const/16 v1, 0x61

    if-lt v0, v1, :cond_0

    const/16 v2, 0x7a

    if-gt v0, v2, :cond_0

    add-int/lit8 v0, v0, -0x54

    .line 37
    rem-int/lit8 v0, v0, 0x1a

    add-int/2addr v0, v1

    int-to-char v0, v0

    aput-char v0, p0, p1

    :cond_0
    add-int/lit8 p1, p1, 0x1

    goto :goto_0

    .line 40
    :cond_1
    new-instance p1, Ljava/lang/String;

    invoke-direct {p1, p0}, Ljava/lang/String;-><init>([C)V

    return-object p1
.end method

.method public static seeded()I
    .registers 3

    .line 69
    new-instance v0, Ljava/util/Random;

    const-wide/16 v1, 0x2a

    invoke-direct {v0, v1, v2}, Ljava/util/Random;-><init>(J)V

    const/16 v1, 0x64

    .line 70
    invoke-virtual {v0, v1}, Ljava/util/Random;->nextInt(I)I

    move-result v0

    return v0
.end method

.method public static seededEscapes([Ljava/lang/Object;)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "out"
        }
    .end annotation

    .line 75
    new-instance v0, Ljava/util/Random;

    const-wide/16 v1, 0x2a

    invoke-direct {v0, v1, v2}, Ljava/util/Random;-><init>(J)V

    const/16 v1, 0x64

    .line 76
    invoke-virtual {v0, v1}, Ljava/util/Random;->nextInt(I)I

    move-result v1

    const/4 v2, 0x0

    .line 77
    aput-object v0, p0, v2

    return v1
.end method

.method public static stepThroughAlias()I
    .registers 3

    const/4 v0, 0x2

    .line 186
    new-array v0, v0, [I

    .line 188
    move-object v1, v0

    check-cast v1, [I

    const/4 v2, 0x3

    .line 189
    invoke-static {v0, v2}, Ljava/util/Arrays;->fill([II)V

    .line 190
    invoke-static {v1}, Ljava/util/Arrays;->hashCode([I)I

    move-result v0

    .line 191
    sput-object v1, Lri/Shapes;->alias:[I

    return v0
.end method

.method public static stepThroughField()I
    .registers 5

    const/4 v0, 0x4

    .line 173
    new-array v0, v0, [I

    .line 174
    new-instance v1, Lri/Shapes$Box;

    invoke-direct {v1, v0}, Lri/Shapes$Box;-><init>([I)V

    .line 175
    invoke-virtual {v1}, Lri/Shapes$Box;->fill()V

    .line 176
    invoke-static {v0}, Ljava/util/Arrays;->hashCode([I)I

    move-result v1

    .line 177
    sget-object v2, Lri/Shapes;->out:[I

    const/4 v3, 0x1

    const/4 v4, 0x0

    invoke-static {v0, v4, v2, v4, v3}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    return v1
.end method

.method public static stepWritesKnownArray()I
    .registers 5

    .line 211
    invoke-static {}, Lri/Shapes;->key()[B

    move-result-object v0

    .line 212
    new-instance v1, Ljava/util/Random;

    const-wide/16 v2, 0x2a

    invoke-direct {v1, v2, v3}, Ljava/util/Random;-><init>(J)V

    .line 213
    invoke-virtual {v1, v0}, Ljava/util/Random;->nextBytes([B)V

    .line 214
    invoke-virtual {v1}, Ljava/util/Random;->nextInt()I

    move-result v1

    .line 215
    sget-object v2, Lri/Shapes;->bytes:[B

    const/4 v3, 0x1

    const/4 v4, 0x0

    invoke-static {v0, v4, v2, v4, v3}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    return v1
.end method

.method static sumAndFill([B)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    const/4 v0, 0x0

    const/16 v1, 0x9

    .line 202
    aput-byte v1, p0, v0

    .line 203
    array-length p0, p0

    return p0
.end method

.method public static trimmed()Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Exception;
        }
    .end annotation

    .line 104
    const-class v0, Ljava/lang/String;

    const/4 v1, 0x0

    new-array v1, v1, [Ljava/lang/Class;

    const-string v1, "trim"

    const/4 v2, 0x0

    invoke-virtual {v0, v1, v2}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    move-result-object v0

    const/4 v1, 0x1

    .line 105
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Method;->setAccessible(Z)V

    .line 106
    const-string v1, "  x "

    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/String;

    return-object v0
.end method
