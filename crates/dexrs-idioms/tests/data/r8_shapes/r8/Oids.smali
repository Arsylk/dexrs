.class public interface abstract Lr8/Oids;
.super Ljava/lang/Object;

.field public static final ecc:Lr8/Oid;
.field public static final root:Lr8/Oid;
.field public static final sha1:Lr8/Oid;
.field public static final sha2:Lr8/Oid;
.field public static final sig:Lr8/Oid;

.method static constructor <clinit>()V
    .registers 6
    new-instance v0, Lr8/Oid;
    const-string v5, "0.4.0"
    invoke-direct {v0, v5}, Lr8/Oid;-><init>(Ljava/lang/String;)V
    sput-object v0, Lr8/Oids;->root:Lr8/Oid;
    const-string v5, "1.1"
    invoke-virtual {v0, v5}, Lr8/Oid;->branch(Ljava/lang/String;)Lr8/Oid;
    move-result-object v1
    sput-object v1, Lr8/Oids;->ecc:Lr8/Oid;
    const-string v5, "4.1"
    invoke-virtual {v1, v5}, Lr8/Oid;->branch(Ljava/lang/String;)Lr8/Oid;
    move-result-object v2
    sput-object v2, Lr8/Oids;->sig:Lr8/Oid;
    const-string v5, "1"
    invoke-virtual {v2, v5}, Lr8/Oid;->branch(Ljava/lang/String;)Lr8/Oid;
    move-result-object v3
    sput-object v3, Lr8/Oids;->sha1:Lr8/Oid;
    const-string v5, "2"
    invoke-virtual {v2, v5}, Lr8/Oid;->branch(Ljava/lang/String;)Lr8/Oid;
    move-result-object v4
    sput-object v4, Lr8/Oids;->sha2:Lr8/Oid;
    return-void
.end method
