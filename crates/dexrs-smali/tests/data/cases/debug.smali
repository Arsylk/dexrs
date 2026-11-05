.class public Lfx/Debug;
.super Ljava/lang/Object;


# virtual methods
.method public dbg(JLjava/util/List;)V
    .registers 7
    .param p1, "a"    # J
    .param p3, "list"    # Ljava/util/List;
        .annotation system Ldalvik/annotation/Signature;
            value = {
                "Ljava/util/List<",
                "Ljava/lang/String;>;"
            }
        .end annotation
    .end param

    .prologue
    .line 5
    .local v0, "x":I
    nop

    .line 6
    .local v1, "x":I, "TT;"
    .end local v0    # "x":I
    .end local v0
    .restart local v0    # "x":I
    nop

    .prologue
    .source "Other.java"
    .line 4
    .end local p0    # "this":Lfx/Debug;
    .end local p1    # "a":J
    .end local p3    # "list":Ljava/util/List;, "Ljava/util/List<Ljava/lang/String;>;"
    .local p47
    .end local p47
    return-void
.end method
