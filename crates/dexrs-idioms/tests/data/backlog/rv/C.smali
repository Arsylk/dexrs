.class public Lrv/C;
.super Lrv/S;

# Two R8-staticized methods calling S.get through super on a C<String> parameter: the
# helper they share is typed through C's own supertype S<T>, not through C<String>.
.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T:",
        "Ljava/lang/Object;",
        ">",
        "Lrv/S<",
        "TT;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lrv/S;-><init>()V
    return-void
.end method

.method public get()Ljava/lang/Object;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TT;"
        }
    .end annotation
    const/4 v0, 0x0
    return-object v0
.end method

.method public static f(Lrv/C;)Ljava/lang/String;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lrv/C<",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/String;"
        }
    .end annotation
    invoke-super {p0}, Lrv/S;->get()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/String;
    return-object v0
.end method

.method public static g(Lrv/C;)Ljava/lang/Object;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lrv/C<",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation
    invoke-super {p0}, Lrv/S;->get()Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method
