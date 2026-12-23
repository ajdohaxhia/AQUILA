<?php
// SPDX-License-Identifier: GPL-3.0-or-later
// Independent of the retired community board. Only theme data and public display names.
declare(strict_types=1);

function respond(int $status, array $result): never {
    http_response_code($status);
    header('Content-Type: application/json; charset=utf-8');
    header('Cache-Control: no-store');
    header('X-Content-Type-Options: nosniff');
    echo json_encode($result, JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
    exit;
}
function ensure(bool $ok, int $code=400): void {
    if (!$ok) throw new DomainException('Request refused', $code);
}
function sql(PDO $db, string $query, array $args=[]): PDOStatement {
    $stmt=$db->prepare($query);
    $stmt->execute($args);
    return $stmt;
}
function checkLabel(mixed $value, int $limit): void {
    ensure(is_string($value) && trim($value)===$value
        && preg_match("/\\A[\\p{L}\\p{N}\\p{M} _.'()&+\\-]{1,$limit}\\z/uD",$value)===1
        && preg_match('/[\p{L}\p{N}]/u',$value)===1 && !str_ends_with($value,'.'));
}
function checkTheme(mixed $text, mixed $icon): void {
    ensure(is_array($icon) && array_is_list($icon) && count($icon)===5);
    foreach ($icon as $c) ensure(is_int($c) && $c>=0 && $c<=0xffffff);
    ensure(is_string($text) && strlen($text)<=49152 && str_ends_with($text,"\n"));
    $lines=explode("\n",substr($text,0,-1));
    ensure(count($lines)<=900 && $lines[0]==='MLStudioThemeVersion=1'
        && in_array($lines[1]??'', ['MLStudioExportSkin=Citrus','MLStudioExportSkin=Lemon'],true));
    foreach (array_slice($lines,2) as $line) {
        ensure(strlen($line)<=156 && str_contains($line,'='));
        [$key,$v]=explode('=',$line,2);
        if ($key==='MLStudioColors') ensure(in_array($v,['Citrus','Lemon'],true));
        elseif (preg_match('/^(?:MLStudioMixer\.[a-zA-Z0-9_-]+\.)?MLStudioColor\.[a-z0-9_]{1,72}$/D',$key))
            ensure(preg_match('/^#[a-fA-F0-9]{6}(?:[a-fA-F0-9]{2})?$/D',$v)===1);
        elseif (preg_match('/^MLStudioStyle\.[a-z0-9_-]{1,72}$/D',$key))
            ensure(preg_match("/\\A[\\p{L}\\p{N} #.,+%&()'\\/_\\-–]{1,64}\\z/uD",$v)===1);
        else {
            ensure(preg_match('/^(?:hue|saturation|lightness|contrast|text|textcolor|selected|highlight|mute|option|stepeven|stepodd|overrideclips|lightmode|meter[0-5]|wave(?:spc|clr)[0-5]|notecolor(?:[0-9]|1[0-5])|(?:pr|pl|ee)grid(?:back|custom|contrast)|backmode|backcolor|MLStudioMixerSkin|MLStudioMixer\.[a-zA-Z0-9. _-]{1,80})$/iD',$key)===1);
            ensure(preg_match('/^-?[0-9]{1,10}(?:\.[0-9]{1,10})?$/D',$v)===1);
        }
    }
}
function library(): PDO {
    $root=realpath($_SERVER['DOCUMENT_ROOT']);
    ensure((bool)$root && dirname($root)!==$root,503);
    $dir=dirname($root).'/ml-theme-library-private';
    if (!is_dir($dir) && !mkdir($dir,0700) && !is_dir($dir)) throw new RuntimeException();
    $db=new PDO('sqlite:'.$dir.'/themes.sqlite',null,null,[PDO::ATTR_ERRMODE=>PDO::ERRMODE_EXCEPTION]);
    $db->exec('PRAGMA busy_timeout=4000;
        CREATE TABLE IF NOT EXISTS themes(id INTEGER PRIMARY KEY AUTOINCREMENT, owner TEXT NOT NULL,
            name TEXT NOT NULL, author TEXT NOT NULL, icon TEXT NOT NULL, body TEXT NOT NULL,
            created INTEGER NOT NULL, UNIQUE(owner,name));
        CREATE TABLE IF NOT EXISTS limits(bucket TEXT PRIMARY KEY, expires INTEGER, n INTEGER);
        CREATE TABLE IF NOT EXISTS salt(id INTEGER PRIMARY KEY, value TEXT NOT NULL);
        INSERT OR IGNORE INTO salt VALUES(1,hex(randomblob(32)));');
    return $db;
}
function rate(PDO $db,string $key,int $period,int $cap): void {
    $until=(intdiv(time(),$period)+1)*$period;
    $key.='-'.$until;
    sql($db,'INSERT INTO limits VALUES(?,?,1) ON CONFLICT(bucket) DO UPDATE SET n=n+1',[$key,$until]);
    ensure((int)sql($db,'SELECT n FROM limits WHERE bucket=?',[$key])->fetchColumn()<=$cap,429);
}
function handle(PDO $db,array $data,string $token,string $ip): array {
    $action=$data['action']??'';
    ensure(in_array($action,['list','get','share','remove'],true));
    if ($action==='get'||$action==='remove') ensure(is_int($data['id']??null) && $data['id']>0);
    if ($action==='share') {
        checkLabel($data['name']??null,48);
        checkLabel($data['author']??null,32);
        checkTheme($data['text']??null,$data['icon']??null);
    }
    $owner='';
    if ($token!=='' || $action==='share' || $action==='remove') {
        ensure(preg_match('/^[a-f0-9]{64}$/D',$token)===1,403);
        $owner=hash('sha256',$token);
    }
    $net=hash_hmac('sha256',substr(inet_pton($ip),0,8),$db->query('SELECT value FROM salt')->fetchColumn());
    $db->exec('BEGIN IMMEDIATE');
    sql($db,'DELETE FROM limits WHERE expires<=?',[time()]);
    rate($db,$net,60,120);
    if ($action==='get') {
        $text=sql($db,'SELECT body FROM themes WHERE id=?',[$data['id']])->fetchColumn();
        ensure(is_string($text),404);
        $result=['text'=>$text];
    } else {
        if ($action==='share') {
            $old=sql($db,'SELECT body,author FROM themes WHERE owner=? AND name=?',[$owner,$data['name']])->fetch(PDO::FETCH_ASSOC);
            if ($old) ensure($old['body']===$data['text'] && $old['author']===$data['author'],409);
            else {
                rate($db,$net.'-posts',86400,30);
                rate($db,$owner.'-posts',86400,12);
                ensure((int)$db->query('SELECT count(*) FROM themes')->fetchColumn()<1000,507);
                sql($db,'INSERT INTO themes(owner,name,author,icon,body,created) VALUES(?,?,?,?,?,?)',
                    [$owner,$data['name'],$data['author'],json_encode($data['icon']),$data['text'],time()]);
            }
        } elseif ($action==='remove') {
            $stmt=sql($db,'DELETE FROM themes WHERE id=? AND owner=?',[$data['id'],$owner]);
            ensure($stmt->rowCount()===1,404);
        }
        $items=[];
        foreach (sql($db,'SELECT id,name,author,icon,owner=? AS mine FROM themes ORDER BY id DESC',[$owner]) as $row) {
            $items[]=['id'=>(int)$row['id'],'name'=>$row['name'],'author'=>$row['author'],
                'icon'=>json_decode($row['icon']),'mine'=>(bool)$row['mine']];
        }
        $result=['items'=>$items];
    }
    $db->exec('COMMIT');
    return $result;
}
if (PHP_SAPI==='cli') return;
ini_set('display_errors','0');
try {
    ensure($_SERVER['REQUEST_METHOD']==='POST',405);
    ensure(strtolower(trim(explode(';',$_SERVER['CONTENT_TYPE']??'')[0]))==='application/json',415);
    ensure(!isset($_SERVER['HTTP_ORIGIN']),403);
    $body=file_get_contents('php://input',false,null,0,53249);
    ensure(is_string($body) && strlen($body)<=53248,413);
    $data=json_decode($body,true,6,JSON_THROW_ON_ERROR);
    ensure(is_array($data));
    respond(200,handle(library(),$data,$_SERVER['HTTP_X_ML_THEME_KEY']??'',$_SERVER['REMOTE_ADDR']));
} catch (DomainException $e) {respond($e->getCode(),['error'=>'Request refused']);}
catch (JsonException $e) {respond(400,['error'=>'Invalid JSON']);}
catch (Throwable $e) {respond(503,['error'=>'Library unavailable']);}
