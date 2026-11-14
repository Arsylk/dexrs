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

    .line 22
    const/4 v0, 0x2

    new-array v0, v0, [I

    sput-object v0, Lri/Shapes;->out:[I

    .line 24
    const/4 v0, 0x1

    new-array v0, v0, [B

    sput-object v0, Lri/Shapes;->bytes:[B

    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 28
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 29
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

    .line 123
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
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 94
    const/4 v0, 0x0

    .line 95
    .local v0, "total":I
    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "abc"

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 96
    .local v1, "sb":Ljava/lang/StringBuilder;
    const/4 v2, 0x0

    .local v2, "i":I
    :goto_0
    if-ge v2, p0, :cond_0

    .line 97
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->reverse()Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    const/4 v4, 0x0

    invoke-virtual {v3, v4}, Ljava/lang/String;->charAt(I)C

    move-result v3

    add-int/2addr v0, v3

    .line 96
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 99
    .end local v2    # "i":I
    :cond_0
    return v0
.end method

.method public static builtInTheLoop(I)I
    .registers 7
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 83
    const/4 v0, 0x0

    .line 84
    .local v0, "total":I
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    if-ge v1, p0, :cond_0

    .line 85
    new-instance v2, Ljava/lang/StringBuilder;

    const-string v3, "abc"

    invoke-direct {v2, v3}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 86
    .local v2, "sb":Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->reverse()Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    .line 87
    .local v3, "a":Ljava/lang/String;
    const/4 v4, 0x0

    invoke-virtual {v3, v4}, Ljava/lang/String;->charAt(I)C

    move-result v4

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->length()I

    move-result v5

    add-int/2addr v4, v5

    add-int/2addr v0, v4

    .line 84
    .end local v2    # "sb":Ljava/lang/StringBuilder;
    .end local v3    # "a":Ljava/lang/String;
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 89
    .end local v1    # "i":I
    :cond_0
    return v0
.end method

.method public static deadHandler(Ljava/lang/String;)I
    .registers 5
    .param p0, "s"    # Ljava/lang/String;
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

    new-array v3, v2, [Ljava/lang/Class;

    invoke-virtual {v0, v1, v3}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    move-result-object v0

    .line 50
    .local v0, "m":Ljava/lang/reflect/Method;
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v1

    .line 51
    .local v1, "n":I
    const-string v3, "abc"

    new-array v2, v2, [Ljava/lang/Object;

    invoke-virtual {v0, v3, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/Integer;

    invoke-virtual {v2}, Ljava/lang/Integer;->intValue()I

    move-result v2
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    add-int/2addr v2, v1

    return v2

    .line 52
    .end local v0    # "m":Ljava/lang/reflect/Method;
    .end local v1    # "n":I
    :catch_0
    move-exception v0

    .line 53
    .local v0, "e":Ljava/lang/reflect/InvocationTargetException;
    invoke-virtual {v0}, Ljava/lang/reflect/InvocationTargetException;->getCause()Ljava/lang/Throwable;

    move-result-object v1

    throw v1
.end method

.method public static foldSiteWritesFoldedArray()I
    .registers 5

    .line 221
    invoke-static {}, Lri/Shapes;->key()[B

    move-result-object v0

    .line 222
    .local v0, "k":[B
    invoke-static {v0}, Lri/Shapes;->sumAndFill([B)I

    move-result v1

    .line 223
    .local v1, "x":I
    sget-object v2, Lri/Shapes;->bytes:[B

    const/4 v3, 0x1

    const/4 v4, 0x0

    invoke-static {v0, v4, v2, v4, v3}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    .line 224
    return v1
.end method

.method public static handlerStoresEscaping()V
    .registers 5
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    .line 144
    const/4 v0, 0x1

    new-array v0, v0, [I

    .line 145
    .local v0, "l":[I
    sput-object v0, Lri/Shapes;->log:[I

    .line 146
    const/4 v1, 0x0

    new-array v2, v1, [Ljava/lang/Class;

    const-class v3, Lri/Shapes;

    const-string v4, "boom"

    invoke-virtual {v3, v4, v2}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    move-result-object v2

    .line 148
    .local v2, "m":Ljava/lang/reflect/Method;
    :try_start_0
    new-array v3, v1, [Ljava/lang/Object;

    const/4 v4, 0x0

    invoke-virtual {v2, v4, v3}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    .line 152
    nop

    .line 153
    return-void

    .line 149
    :catch_0
    move-exception v3

    .line 150
    .local v3, "e":Ljava/lang/reflect/InvocationTargetException;
    const/4 v4, 0x7

    aput v4, v0, v1

    .line 151
    invoke-virtual {v3}, Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;

    move-result-object v1

    throw v1
.end method

.method static key()[B
    .registers 1

    .line 197
    const/4 v0, 0x4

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
    .param p0, "s"    # Ljava/lang/String;
    .param p1, "m"    # Ljava/lang/reflect/Method;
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

    .line 61
    .local v0, "n":I
    const/4 v1, 0x0

    new-array v1, v1, [Ljava/lang/Object;

    invoke-virtual {p1, p0, v1}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/Integer;

    invoke-virtual {v1}, Ljava/lang/Integer;->intValue()I

    move-result v1
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    add-int/2addr v1, v0

    return v1

    .line 62
    .end local v0    # "n":I
    :catch_0
    move-exception v0

    .line 63
    .local v0, "e":Ljava/lang/reflect/InvocationTargetException;
    invoke-virtual {v0}, Ljava/lang/reflect/InvocationTargetException;->getCause()Ljava/lang/Throwable;

    move-result-object v1

    throw v1
.end method

.method public static merged(ZLjava/lang/String;Ljava/lang/String;)I
    .registers 8
    .param p0, "flag"    # Z
    .param p1, "a"    # Ljava/lang/String;
    .param p2, "b"    # Ljava/lang/String;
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

    .line 128
    if-eqz p0, :cond_0

    move-object v0, p1

    goto :goto_0

    :cond_0
    move-object v0, p2

    .line 129
    .local v0, "s":Ljava/lang/String;
    :goto_0
    const-class v1, Ljava/lang/String;

    const-string v2, "length"

    const/4 v3, 0x0

    new-array v4, v3, [Ljava/lang/Class;

    invoke-virtual {v1, v2, v4}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    move-result-object v1

    .line 130
    .local v1, "m":Ljava/lang/reflect/Method;
    new-array v2, v3, [Ljava/lang/Object;

    invoke-virtual {v1, v0, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/Integer;

    invoke-virtual {v2}, Ljava/lang/Integer;->intValue()I

    move-result v2

    return v2
.end method

.method static rot(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;
    .registers 7
    .param p0, "ignored"    # Ljava/lang/Object;
    .param p1, "s"    # Ljava/lang/String;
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

    move-result-object v0

    .line 34
    .local v0, "c":[C
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    array-length v2, v0

    if-ge v1, v2, :cond_1

    .line 35
    aget-char v2, v0, v1

    .line 36
    .local v2, "x":C
    const/16 v3, 0x61

    if-lt v2, v3, :cond_0

    const/16 v4, 0x7a

    if-gt v2, v4, :cond_0

    .line 37
    add-int/lit8 v4, v2, -0x61

    add-int/lit8 v4, v4, 0xd

    rem-int/lit8 v4, v4, 0x1a

    add-int/2addr v4, v3

    int-to-char v3, v4

    aput-char v3, v0, v1

    .line 34
    .end local v2    # "x":C
    :cond_0
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 40
    .end local v1    # "i":I
    :cond_1
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    return-object v1
.end method

.method public static seeded()I
    .registers 3

    .line 69
    new-instance v0, Ljava/util/Random;

    const-wide/16 v1, 0x2a

    invoke-direct {v0, v1, v2}, Ljava/util/Random;-><init>(J)V

    .line 70
    .local v0, "r":Ljava/util/Random;
    const/16 v1, 0x64

    invoke-virtual {v0, v1}, Ljava/util/Random;->nextInt(I)I

    move-result v1

    return v1
.end method

.method public static seededEscapes([Ljava/lang/Object;)I
    .registers 4
    .param p0, "out"    # [Ljava/lang/Object;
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

    .line 76
    .local v0, "r":Ljava/util/Random;
    const/16 v1, 0x64

    invoke-virtual {v0, v1}, Ljava/util/Random;->nextInt(I)I

    move-result v1

    .line 77
    .local v1, "v":I
    const/4 v2, 0x0

    aput-object v0, p0, v2

    .line 78
    return v1
.end method

.method public static stepThroughAlias()I
    .registers 4

    .line 186
    const/4 v0, 0x2

    new-array v0, v0, [I

    .line 187
    .local v0, "a":[I
    move-object v1, v0

    .line 188
    .local v1, "o":Ljava/lang/Object;
    move-object v2, v1

    check-cast v2, [I

    .line 189
    .local v2, "b":[I
    const/4 v3, 0x3

    invoke-static {v0, v3}, Ljava/util/Arrays;->fill([II)V

    .line 190
    invoke-static {v2}, Ljava/util/Arrays;->hashCode([I)I

    move-result v3

    .line 191
    .local v3, "x":I
    sput-object v2, Lri/Shapes;->alias:[I

    .line 192
    return v3
.end method

.method public static stepThroughField()I
    .registers 6

    .line 173
    const/4 v0, 0x4

    new-array v0, v0, [I

    .line 174
    .local v0, "a":[I
    new-instance v1, Lri/Shapes$Box;

    invoke-direct {v1, v0}, Lri/Shapes$Box;-><init>([I)V

    .line 175
    .local v1, "b":Lri/Shapes$Box;
    invoke-virtual {v1}, Lri/Shapes$Box;->fill()V

    .line 176
    invoke-static {v0}, Ljava/util/Arrays;->hashCode([I)I

    move-result v2

    .line 177
    .local v2, "x":I
    sget-object v3, Lri/Shapes;->out:[I

    const/4 v4, 0x1

    const/4 v5, 0x0

    invoke-static {v0, v5, v3, v5, v4}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    .line 178
    return v2
.end method

.method public static stepWritesKnownArray()I
    .registers 6

    .line 211
    invoke-static {}, Lri/Shapes;->key()[B

    move-result-object v0

    .line 212
    .local v0, "k":[B
    new-instance v1, Ljava/util/Random;

    const-wide/16 v2, 0x2a

    invoke-direct {v1, v2, v3}, Ljava/util/Random;-><init>(J)V

    .line 213
    .local v1, "r":Ljava/util/Random;
    invoke-virtual {v1, v0}, Ljava/util/Random;->nextBytes([B)V

    .line 214
    invoke-virtual {v1}, Ljava/util/Random;->nextInt()I

    move-result v2

    .line 215
    .local v2, "x":I
    sget-object v3, Lri/Shapes;->bytes:[B

    const/4 v4, 0x1

    const/4 v5, 0x0

    invoke-static {v0, v5, v3, v5, v4}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    .line 216
    return v2
.end method

.method static sumAndFill([B)I
    .registers 3
    .param p0, "k"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    .line 202
    const/4 v0, 0x0

    const/16 v1, 0x9

    aput-byte v1, p0, v0

    .line 203
    array-length v0, p0

    return v0
.end method

.method public static trimmed()Ljava/lang/String;
    .registers 4
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Exception;
        }
    .end annotation

    .line 104
    const-class v0, Ljava/lang/String;

    const/4 v1, 0x0

    new-array v2, v1, [Ljava/lang/Class;

    const-string v3, "trim"

    invoke-virtual {v0, v3, v2}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    move-result-object v0

    .line 105
    .local v0, "m":Ljava/lang/reflect/Method;
    const/4 v2, 0x1

    invoke-virtual {v0, v2}, Ljava/lang/reflect/Method;->setAccessible(Z)V

    .line 106
    const-string v2, "  x "

    new-array v1, v1, [Ljava/lang/Object;

    invoke-virtual {v0, v2, v1}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/String;

    return-object v1
.end method
