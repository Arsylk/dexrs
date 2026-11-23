.class public final Ls0;
.super Ljava/lang/Object;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"

# interfaces
.implements Lf;


# instance fields
.field public final a:Li;

.field public final synthetic b:Lj0;


# direct methods
.method public constructor <init>(Li;Lj0;)V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p2, p0, Ls0;->b:Lj0;

    .line 5
    .line 6
    iput-object p1, p0, Ls0;->a:Li;

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final b()Li;
    .registers 1

    .line 1
    iget-object p0, p0, Ls0;->a:Li;

    .line 2
    .line 3
    return-object p0
.end method

.method public final d(Ljava/lang/Object;)V
    .registers 3

    .line 1
    new-instance v0, Lo0;

    .line 2
    .line 3
    invoke-direct {v0, p1}, Lo0;-><init>(Ljava/lang/Object;)V

    .line 4
    .line 5
    .line 6
    iget-object p0, p0, Ls0;->b:Lj0;

    .line 7
    .line 8
    iput-object v0, p0, Lj0;->a:Lo0;

    .line 9
    .line 10
    return-void
.end method
