.class public Lfx/smali/debug/Debug;
.super Ljava/lang/Object;
.source "Debug.java"


# instance fields
.field private count:I


# direct methods
.method public constructor <init>()V
    .registers 1

    .prologue
    .line 7
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 8
    return-void
.end method

.method public static anonymousParams(IJLjava/lang/Object;)I
    .registers 5
    .param p1, "middle"    # J

    .prologue
    return p0
.end method

.method public static bare(I)I
    .registers 1

    return p0
.end method

.method public static farLines(I)I
    .registers 3

    .line 1
    const/4 v0, 0x0

    const/16 v1, 0x8

    new-array v1, v1, [I

    fill-array-data v1, :array_0

    .line 70000
    const/4 v0, 0x1

    .line 5
    add-int/2addr v0, p0

    .line 6
    return v0

    nop

    :array_0
    .array-data 4
        0x0
        0x1
        0x2
        0x3
        0x4
        0x5
        0x6
        0x7
    .end array-data
.end method

.method public static native nat(I)I
.end method

.method public static reorder(I)I
    .registers 3

    const/4 v0, 0x1

    .line 50
    .local v0, "a":I
    add-int v1, v0, p0

    .line 48
    .local v1, "b":I
    add-int/2addr v1, v0

    .line 49
    add-int/2addr v1, p0

    .line 60
    .line 59
    .end local v0    # "a":I
    return v1
.end method

.method public static reuse(I)I
    .registers 3
    .param p0, "n"    # I

    .prologue
    .line 70
    move v0, p0

    .local v0, "i":I
    add-int/lit8 p0, v0, 0x1

    .line 71
    .end local v0    # "i":I
    const-string v0, "s"

    .local v0, "s":Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v1

    add-int/2addr p0, v1

    .line 72
    .end local v0    # "s":Ljava/lang/String;
    const-wide/16 v0, 0x2

    .local v0, "w":J
    long-to-int v1, v0

    add-int/2addr p0, v1

    .line 73
    .end local v0    # "w":J
    return p0
.end method


# virtual methods
.method public compute(ILjava/lang/String;Ljava/util/List;)I
    .registers 8
    .param p1, "first"    # I
    .param p2, "second"    # Ljava/lang/String;
    .param p3, "items"    # Ljava/util/List;

    .prologue
    .line 20
    const/4 v0, 0x0

    .line 21
    .local v0, "acc":I
    invoke-virtual {p2}, Ljava/lang/String;->length()I

    move-result v1

    .local v1, "len":I
    add-int/2addr v0, v1

    .line 22
    .end local v1    # "len":I
    invoke-interface {p3}, Ljava/util/List;->size()I

    move-result v1

    .local v1, "size":I
    add-int/2addr v0, v1

    .line 25
    .end local v1    # "size":I
    const/4 v2, 0x0

    .line 26
    .local v2, "list":Ljava/util/List;, "Ljava/util/List<Ljava/lang/Integer;>;"
    if-eqz v2, :cond_0

    .line 27
    invoke-interface {v2}, Ljava/util/List;->size()I

    move-result v3

    .local v3, "n":I
    add-int/2addr v0, v3

    .line 40
    .end local v3    # "n":I
    .end local v2    # "list":Ljava/util/List;, "Ljava/util/List<Ljava/lang/Integer;>;"
    .restart local v1    # "size":I
    :cond_0
    add-int/2addr v0, v1

    .line 15
    .end local v1    # "size":I
    iget p0, p0, Lfx/smali/debug/Debug;->count:I

    .local p0, "c":I
    add-int/2addr v0, p0

    .line 300
    .end local p0    # "c":I
    const-wide/16 p1, 0x1

    .local p1, "wide":J
    long-to-int p0, p1

    add-int/2addr v0, p0

    .prologue
    .line 301
    .end local p1    # "wide":J
    return v0
.end method

.method public params(I)I
    .registers 3
    .param p1, "x"    # I

    .prologue
    .line 80
    move v0, p1

    .line 81
    .local v0, "copy":I
    .end local p1    # "x":I
    .local p1, "renamed":I
    add-int/2addr v0, p1

    iput v0, p0, Lfx/smali/debug/Debug;->count:I

    .line 82
    return v0
.end method
