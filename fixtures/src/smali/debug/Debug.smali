# Hand-written debug info: .source, .param with and without names, .prologue/.epilogue,
# .line with small and large forward jumps and a backward jump, .local with and without
# a signature, .end local, .restart local, and locals that share a register.
.class public Lfx/smali/debug/Debug;
.super Ljava/lang/Object;
.source "Debug.java"

.field private count:I

.method public constructor <init>()V
    .registers 1
    .prologue
    .line 7
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    .line 8
    return-void
.end method

# every directive in one method, with a generic local and a local whose register is reused
.method public compute(ILjava/lang/String;Ljava/util/List;)I
    .registers 8
    .param p1, "first"    # I
    .param p2, "second"    # Ljava/lang/String;
    .param p3, "items"    # Ljava/util/List;, "Ljava/util/List<Ljava/lang/String;>;"
    .prologue
    .line 20
    const/4 v0, 0x0
    .local v0, "acc":I
    .line 21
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
    .local v2, "list":Ljava/util/List;, "Ljava/util/List<Ljava/lang/Integer;>;"
    .line 26
    if-eqz v2, :skip
    .line 27
    invoke-interface {v2}, Ljava/util/List;->size()I
    move-result v3
    .local v3, "n":I
    add-int/2addr v0, v3
    .end local v3    # "n":I
    :skip
    .line 40
    .end local v2    # "list":Ljava/util/List;, "Ljava/util/List<Ljava/lang/Integer;>;"
    .restart local v1    # "size":I
    add-int/2addr v0, v1
    .line 15
    .end local v1    # "size":I
    iget v4, p0, Lfx/smali/debug/Debug;->count:I
    .local v4, "c":I
    add-int/2addr v0, v4
    .line 300
    .end local v4    # "c":I
    const-wide/16 v5, 0x1
    .local v5, "wide":J
    long-to-int v4, v5
    add-int/2addr v0, v4
    .end local v5    # "wide":J
    .line 301
    .epilogue
    return v0
.end method

# parameters without names, a parameter named only partially, and no line numbers
.method public static anonymousParams(IJLjava/lang/Object;)I
    .registers 5
    .param p1, "middle"    # J
    .prologue
    return p0
.end method

# locals that start before any line and a line table that goes backwards
.method public static reorder(I)I
    .registers 3
    const/4 v0, 0x1
    .local v0, "a":I
    .line 50
    add-int v1, v0, p0
    .local v1, "b":I
    .line 48
    add-int/2addr v1, v0
    .line 49
    add-int/2addr v1, p0
    .line 60
    .end local v0    # "a":I
    .line 59
    return v1
.end method

# the same register holding locals of three different types in sequence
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

# a method with no debug info at all
.method public static bare(I)I
    .registers 1
    return p0
.end method

# a native and an abstract method have no code and no debug info
.method public static native nat(I)I
.end method

# a large line number and a large address advance between line entries
.method public static farLines(I)I
    .registers 3
    .line 1
    const/4 v0, 0x0
    const/16 v1, 0x8
    new-array v1, v1, [I
    fill-array-data v1, :table
    .line 70000
    const/4 v0, 0x1
    .line 5
    add-int/2addr v0, p0
    .line 6
    return v0
    :table
    .array-data 4
        0x0 0x1 0x2 0x3 0x4 0x5 0x6 0x7
    .end array-data
.end method

# the this local is implicit; an instance method with .local on the parameter registers
.method public params(I)I
    .registers 3
    .param p1, "x"    # I
    .prologue
    .line 80
    move v0, p1
    .local v0, "copy":I
    .end local p1    # "x":I
    .line 81
    .local p1, "renamed":I
    add-int/2addr v0, p1
    iput v0, p0, Lfx/smali/debug/Debug;->count:I
    .line 82
    return v0
.end method
