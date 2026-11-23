.class public final Lt6;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Ljava/lang/Iterable;
.implements Lb3;


# instance fields
.field public final a:Lf6;

.field public final b:I

.field public final c:Ld2;

.field public final d:Lf;


# direct methods
.method public constructor <init>(Lf6;ILd2;Lf;)V
    .registers 5

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lt6;->a:Lf6;

    .line 5
    .line 6
    iput p2, p0, Lt6;->b:I

    .line 7
    .line 8
    iput-object p3, p0, Lt6;->c:Ld2;

    .line 9
    .line 10
    iput-object p4, p0, Lt6;->d:Lf;

    .line 11
    .line 12
    return-void
.end method


# virtual methods
.method public final iterator()Ljava/util/Iterator;
    .registers 5

    .line 1
    new-instance v0, Ls6;

    .line 2
    .line 3
    iget-object v1, p0, Lt6;->c:Ld2;

    .line 4
    .line 5
    iget-object v2, p0, Lt6;->d:Lf;

    .line 6
    .line 7
    iget-object v3, p0, Lt6;->a:Lf6;

    .line 8
    .line 9
    iget p0, p0, Lt6;->b:I

    .line 10
    .line 11
    invoke-direct {v0, v3, p0, v1, v2}, Ls6;-><init>(Lf6;ILd2;Lf;)V

    .line 12
    .line 13
    .line 14
    return-object v0
.end method
