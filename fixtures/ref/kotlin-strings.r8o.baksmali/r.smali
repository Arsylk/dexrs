.class public final Lr;
.super Ljava/lang/Object;
.source "r8-map-id-e9bcdb8ac340637d2727a43b7e410632726e1c0291696ff97215de441e72dcd6"

# interfaces
.implements Ljava/lang/Iterable;


# instance fields
.field public final synthetic a:Lj;


# direct methods
.method public constructor <init>(Lj;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lr;->a:Lj;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final iterator()Ljava/util/Iterator;
    .registers 2

    .line 1
    new-instance v0, Li;

    .line 2
    .line 3
    iget-object p0, p0, Lr;->a:Lj;

    .line 4
    .line 5
    invoke-direct {v0, p0}, Li;-><init>(Lj;)V

    .line 6
    .line 7
    .line 8
    return-object v0
.end method
